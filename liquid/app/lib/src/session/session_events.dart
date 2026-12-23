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
      unawaited(_confirmations.add());
    }
  }

  void _apply(BridgeEvent event) {
    if (event.kind == .agentChanged) {
      unawaited(_state.agents.agentChanged());
      unawaited(tools.read());
      unawaited(readHandoff());
      unawaited(_readTitle());
      return;
    }
    if (event.kind == .fellBehind || event.kind == .rolledBack) {
      unawaited(_reload());
      return;
    }
    if (event.sequence <= _sequence && !_newerActivity(event)) return;
    switch (event.kind) {
      case .turnStarted || .turnsChanged || .turnCompleted || .turnAborted:
        unawaited(_readTurns(ended: event.kind != .turnStarted));
        if (event.kind == .turnCompleted) {
          unawaited(_state.agents.turnEnded());
        }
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
        unawaited(readStatistics());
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

  Future<void> _readTurns({required bool ended}) async {
    final session = _session;
    if (session == null) return;
    final turnRead = ++_turnReads;
    try {
      final read = await session.turns();
      if (_left) return;
      if (turnRead == _turnReads) {
        _setTurns(read);
        _status();
      }
      if (ended) {
        unawaited(
          _fill('the repositories', session.repositories, repositories),
        );
        await _readTitle();
        if (_left) return;
        unawaited(readChanges());
        unawaited(readStatistics());
        unawaited(_state.loadStart());
      }
    } on Object catch (error) {
      _warn('Could not read the turns: $error');
    }
  }

  Future<void> _readTitle() async {
    final session = _session;
    if (session == null) return;
    final titleRead = ++_titleReads;
    await _read('the title', session.title, (title) {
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

  Future<void> _reload() async {
    final session = _session;
    if (session == null) return;
    final reload = ++_reloads;
    _held ??= [];
    try {
      final snapshot = await session.snapshot();
      if (_left || reload != _reloads) return;
      final held = _held ?? const <BridgeEvent>[];
      _restore(snapshot);
      _replay(held, snapshot.sequence);
      unawaited(_readTitle());
      unawaited(_state.agents.load());
      unawaited(readChanges());
      unawaited(readStatistics());
    } on Object catch (error) {
      if (!_left && reload == _reloads) {
        _replay(_held ?? const [], _sequence);
        _state.notify(.warning, 'Could not reload the Chat: $error');
      }
    }
  }
}
