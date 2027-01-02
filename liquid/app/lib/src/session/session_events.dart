part of 'session_state.dart';

class Confirmations(final Future<void>? Function(int applied) _confirm) {
  var _applied = 0;
  var _confirmed = 0;
  var _confirming = false;

  Future<void> add() async {
    _applied++;
    if (_confirming) return;
    _confirming = true;
    try {
      while (_confirmed < _applied) {
        final applied = _applied;
        final told = _confirm(applied);
        if (told == null) return;
        await told;
        _confirmed = applied;
      }
    } on Object catch (_) {
    } finally {
      _confirming = false;
    }
  }
}

extension ThreadEvents on ThreadSession {
  void _restore(BridgeSnapshot snapshot) {
    readingChat.value = false;
    _sequence = snapshot.sequence;
    _held = null;
    _byId.clear();
    _restoreHandoff(snapshot.handoff);
    activity.value = snapshot.activity;
    tools.restore(snapshot);
    for (final read in snapshot.transcript) {
      _byId[read.item.id] = _viewOf(read);
    }
    final requestsById = {
      for (final request in snapshot.requests)
        request.id: _currentRequest(request),
    };
    _requestsById
      ..clear()
      ..addAll(requestsById);
    _state._answering.removeWhere(
      (ask) => ask.$1 == key && !_requestsById.containsKey(ask.$2),
    );
    requests.value = _asked;
    _log = ChatLog(_byId.values, snapshot.turns);
    _setTurns(snapshot.turns);
    _status();
    if (linked == null) _startsAt(snapshot.earlier, snapshot.start);
  }

  ItemView _viewOf(BridgeTranscriptItem read) {
    final view = _view(read.item, read.turn, read.place)
      ..text.value = read.text;
    if (read.item.ended) view.end(read.item);
    return view;
  }

  ItemView _view(BridgeItem item, int turn, int? place) => ItemView(
    id: item.id,
    kind: item.kind,
    turn: turn,
    place: place,
    routine: item.routine,
    messageId: item.messageId,
    warning: item.warning,
    opening: item.opening,
    freshSession: item.freshSession,
  )..update(item);

  void _setTurns(List<BridgeTurn> read) {
    final before = lastFinished;
    turns.value = read;
    final after = lastFinished;
    if (after != null && after != before) fileChanges.value = [];
    queued.value = [
      for (final turn in read)
        if (turn.status == .queued && turn.queued?.source != .completion) turn,
    ];
    _state.composerDrafts.queuedTurns(
      draftOfThread(key),
      queued.value.map((turn) => turn.number),
    );
    _log.showTurns(read);
    items.value = _log.items;
  }

  List<BridgeRequest> get _asked => [
    for (final r in _requestsById.values)
      if (r.secret == null) r,
  ];

  BridgeRequest _currentRequest(BridgeRequest request) {
    final current = _requestsById[request.id];
    return current != null && current == request ? current : request;
  }

  void _status() {
    _state.composerDrafts.retainAnswers(draftOfThread(key), _requestsById);
    final pending = _asked;
    request.value = pending.firstOrNull;
    final secret = secretRequest.value;
    if (secret != null &&
        !_requestsById.containsKey(secret.id) &&
        !_state.outcomes.value.containsKey((key, 'secret', secret.id))) {
      _secretEnded(secret, 'Request ended', done: false);
    }
    secretRequest.value = _requestsById.values
        .where((r) => r.secret != null)
        .firstOrNull;
    if (!listEquals(pending, requests.value)) {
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
      unawaited(_confirmations.add());
    }
  }

  void _apply(BridgeEvent event) {
    if (event.kind == .agentChanged) {
      unawaited(_state.agents.agentChanged(address));
      unawaited(tools.read());
      unawaited(readHandoff());
      unawaited(_readTitle());
      _readOwed();
      return;
    }
    if (event.kind == .fellBehind || event.kind == .rolledBack) {
      if (event.snapshot case final snapshot?) {
        _startOver(snapshot, (_) => false);
      } else {
        unawaited(_reload());
      }
      return;
    }
    if (event.sequence <= _sequence) return;
    if (event.kind == .itemCompleted) {
      final item = event.item!;
      if (item.kind == .dynamicToolCall) unawaited(readAgentChanges());
      final used = item.used;
      if (used != null &&
          used.action == .edit &&
          used.files.isNotEmpty &&
          !item.failed &&
          !item.declined &&
          !item.stopped) {
        fileChanges.value = [...used.files];
      }
    }
    if (_isUnread(event)) {
      _late?.add(event);
      return;
    }
    final known = _byId[event.item?.id];
    if (known != null && event.sequence <= known.readAt) return;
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
        final view = _view(event.item!, event.turn ?? 0, event.place);
        final known = _byId.containsKey(view.id);
        _byId[view.id] = view;
        if (known) {
          _log = ChatLog(_byId.values, turns.value);
        } else {
          _log.add(view);
        }
        items.value = _log.items;
      case .contentDelta:
        final view = _byId[event.item!.id];
        if (view != null) view.text.value += event.text ?? '';
      case .itemUpdated:
        final view = _byId[event.item!.id];
        if (view != null) {
          view.update(event.item!);
          _log.touch(view);
          items.value = _log.items;
        }
      case .agentChanged || .threadsChanged:
        return;
      case .itemCompleted:
        final view = _byId[event.item!.id];
        if (view != null) {
          view
            ..end(event.item!)
            ..text.value = event.text ?? view.text.value;
          _log.touch(view);
          items.value = _log.items;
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
        _requestsById[event.request!.id] = _currentRequest(event.request!);
      case .requestResolved:
        _requestsById.remove(event.requestId);
        _state._answering.remove((key, event.requestId));
      case .fellBehind || .rolledBack:
        break;
    }
    _status();
  }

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
    if (linked == null && earlier.value == .failed) earlier.value = .more;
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

  void _replay(List<BridgeEvent> held, bool Function(BridgeEvent) isAfter) {
    _held = null;
    for (final event in held) {
      if (isAfter(event) || event.kind == .agentChanged) {
        _receive(event);
      } else {
        unawaited(_confirmations.add());
      }
    }
  }

  void _startOver(BridgeSnapshot snapshot, bool Function(BridgeEvent) isAfter) {
    final held = _held ?? const <BridgeEvent>[];
    _reload.settle();
    _restore(snapshot);
    _replay(held, isAfter);
    unawaited(_turnEndRead());
    unawaited(_state.agents.load());
  }

  Future<bool> _readSnapshot() async {
    final session = _session;
    if (session == null) return true;
    _handoffReads++;
    _held ??= [];
    try {
      final snapshot = await session.snapshot();
      if (!_left && _reload.awaited) {
        _startOver(snapshot, (event) => event.sequence > snapshot.sequence);
      }
      return true;
    } on Object catch (error) {
      if (!_left && _reload.awaited) {
        _replay(_held ?? const [], (event) => event.sequence > _sequence);
        _state.notify(.warning, 'Could not reload the Chat: $error');
      }
      return false;
    }
  }
}
