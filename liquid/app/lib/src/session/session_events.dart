part of 'session_state.dart';

extension ThreadEvents on ThreadSession {
  void _restore(BridgeSnapshot snapshot) {
    readingChat.value = false;
    _sequence = snapshot.sequence;
    _held = null;
    _byId.clear();
    handoff.value = snapshot.handoff;
    activity.value = snapshot.activity;
    tools.restore(snapshot);
    for (final BridgeTranscriptItem(:item, :turn, :text)
        in snapshot.transcript) {
      final view = _byId[item.id] = _view(item, turn)..text.value = text;
      if (item.ended) view.end(item);
    }
    _requestsById
      ..clear()
      ..addEntries(snapshot.requests.map((r) => MapEntry(r.id, r)));
    requests.value = _asked;
    _setTurns(snapshot.turns);
    _status();
  }

  ItemView _view(BridgeItem item, int turn) => ItemView(
    id: item.id,
    kind: item.kind,
    turn: turn,
    routine: item.routine,
    messageId: item.messageId,
    warning: item.warning,
    opening: item.opening,
    freshSession: item.freshSession,
  )..update(item);

  void _setTurns(List<BridgeTurn> read) {
    turns.value = read;
    queued.value = [
      for (final turn in read)
        if (turn.status == .queued && turn.queued?.source != .completion) turn,
    ];
    final ends = {
      for (final turn in read)
        if (turn.checkpoint) turn.number: turn,
    };
    final rows = <ItemView>[];
    final views = _byId.values.toList();
    for (var index = 0; index < views.length; index++) {
      final view = views[index];
      rows.add(view);
      final last =
          index == views.length - 1 || views[index + 1].turn != view.turn;
      final end = ends[view.turn];
      if (last && end != null) {
        rows.add(
          ItemView(
            id: -end.number,
            kind: .assistantMessage,
            turn: end.number,
            turnEnd: end,
          ),
        );
      }
    }
    items.value = rows;
  }

  List<BridgeRequest> get _asked => [
    for (final r in _requestsById.values)
      if (r.secret == null) r,
  ];

  void _status() {
    final pending = _asked;
    request.value = pending.firstOrNull;
    secretRequest.value = _requestsById.values
        .where((r) => r.secret != null)
        .firstOrNull;
    if (!listEquals(
      [for (final r in pending) r.id],
      [for (final r in requests.value) r.id],
    )) {
      requests.value = pending;
    }
    final running = turns.value.any((t) => t.status == .running);
    status.value = _requestsById.isNotEmpty
        ? RunStatus.waitingForYou
        : running
        ? RunStatus.running
        : RunStatus.idle;
  }

  void _receive(BridgeEvent event) {
    final held = _held;
    if (held != null &&
        event.kind != .fellBehind &&
        event.kind != .rolledBack) {
      held.add(event);
      return;
    }
    try {
      _apply(event);
    } finally {
      _applied++;
      if (!_confirming) unawaited(_confirm());
    }
  }

  Future<void> _confirm() async {
    final session = _session;
    if (session == null) return;
    _confirming = true;
    try {
      while (!_left && _confirmed < _applied) {
        final applied = _applied;
        await session.confirmApplied(applied);
        if (_left) return;
        _confirmed = applied;
      }
    } on Object catch (_) {
    } finally {
      _confirming = false;
    }
  }

  void _apply(BridgeEvent event) {
    if (event.kind == .agentChanged) {
      unawaited(_state.agents.agentChanged());
      unawaited(tools.read());
      unawaited(readHandoff());
      unawaited(_readTitle());
      _readOwed();
      return;
    }
    if (event.kind == .fellBehind || event.kind == .rolledBack) {
      if (event.snapshot case final snapshot?) {
        _startOver(snapshot);
      } else {
        unawaited(_reload());
      }
      return;
    }
    if (event.sequence <= _sequence && !_newerActivity(event)) return;
    switch (event.kind) {
      case .turnStarted:
        break;
      case .turnsChanged:
        _setTurns(_turnsWith(event));
        final ended = event.turns.any(
          (turn) => turn.status == .completed || turn.status == .aborted,
        );
        if (ended || event.turns.isEmpty) {
          unawaited(_turnEndRead());
        }
      case .turnCompleted:
        unawaited(_turnEndRead());
        unawaited(_state.agents.turnEnded());
      case .turnAborted:
        unawaited(_turnEndRead());
      case .itemStarted:
        final view = _view(event.item!, event.turn ?? 0);
        _byId[view.id] = view;
        _setTurns(turns.value);
      case .contentDelta:
        final view = _byId[event.item!.id];
        if (view != null) view.text.value += event.text ?? '';
      case .itemUpdated:
        final view = _byId[event.item!.id];
        if (view != null) {
          view.update(event.item!);
          items.value = [...items.value];
        }
      case .agentChanged || .threadsChanged:
        return;
      case .itemCompleted:
        if (event.item!.kind == .dynamicToolCall) {
          unawaited(readAgentChanges());
        }
        final view = _byId[event.item!.id];
        if (view != null) {
          view
            ..end(event.item!)
            ..text.value = event.text ?? view.text.value;
          items.value = [...items.value];
        }
      case .modelRequestCompleted:
        totals.value = totals.value.add(event.usage!);
        unawaited(readUsage());
      case .activityChanged:
        activity.value = event.activity ?? idleActivity;
      case .threadChanged:
        unawaited(readHandoff());
        unawaited(_readTitle());
      case .requestOpened:
        _requestsById[event.request!.id] = event.request!;
      case .requestResolved:
        _requestsById.remove(event.requestId);
      case .fellBehind || .rolledBack:
        break;
    }
    _status();
  }

  bool _newerActivity(BridgeEvent event) =>
      event.kind == .activityChanged &&
      (event.activity?.revision ?? 0) > activity.value.revision;

  List<BridgeTurn> _turnsWith(BridgeEvent event) {
    final byNumber = {
      for (final turn in turns.value) turn.number: turn,
      for (final turn in event.turns) turn.number: turn,
    };
    return switch (event.turnOrder) {
      null => byNumber.values.toList(),
      final order => [for (final number in order) ?byNumber[number]],
    };
  }

  void _readOwed() {
    unawaited(_reload.again());
    unawaited(_turnEndRead.again());
    unawaited(_usageRead.again());
    if (statistics.watched) unawaited(_statisticsRead.again());
    if (_changesOwed) _refreshChanges();
  }

  Future<bool> _readTurnEnd() async {
    final session = _session;
    if (session == null) return true;
    unawaited(_state.loadStart());
    unawaited(readUsage());
    _refreshChanges();
    final read = await Future.wait([
      _fill('the repositories', session.repositories, repositories),
      _readTitle(),
    ]);
    return !read.contains(false);
  }

  Future<bool> _readTitle() async {
    final session = _session;
    if (session == null) return true;
    final titleRead = ++_titleReads;
    return _read('the title', session.title, (title) {
      if (titleRead == _titleReads) sessionTitle.value = title;
    });
  }

  void _replay(List<BridgeEvent> held, int after) {
    _held = null;
    for (final event in held) {
      if (event.sequence > after ||
          _newerActivity(event) ||
          event.kind == .agentChanged) {
        _receive(event);
      }
    }
  }

  void _startOver(BridgeSnapshot snapshot) {
    final held = _held ?? const <BridgeEvent>[];
    _reload.settle();
    _restore(snapshot);
    _replay(held, snapshot.sequence);
    unawaited(_turnEndRead());
    unawaited(_state.agents.load());
  }

  Future<bool> _readSnapshot() async {
    final session = _session;
    if (session == null) return true;
    _held ??= [];
    try {
      final snapshot = await session.snapshot();
      if (!_left && _reload.awaited) _startOver(snapshot);
      return true;
    } on Object catch (error) {
      if (!_left && _reload.awaited) {
        _replay(_held ?? const [], _sequence);
        _state.notify(.warning, 'Could not reload the Chat: $error');
      }
      return false;
    }
  }
}
