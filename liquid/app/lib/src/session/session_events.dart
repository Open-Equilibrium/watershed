part of 'session_state.dart';

extension ThreadEvents on ThreadSession {
  void _restore(BridgeSnapshot snapshot) {
    readingChat.value = false;
    _sequence = snapshot.sequence;
    _held = null;
    _byId.clear();
    handoff.value = snapshot.handoff;
    final transcript = snapshot.transcript;
    for (final entry in transcript) {
      _byId[_view(entry.item, entry.turn).id] = _settled(
        _view(entry.item, entry.turn),
        entry,
      );
    }
    _requestsById
      ..clear()
      ..addEntries(snapshot.requests.map((r) => MapEntry(r.id, r)));
    requests.value = _asked;
    _setTurns(snapshot.turns);
    _status();
  }

  ItemView _settled(ItemView view, BridgeTranscriptItem entry) {
    view.text.value = entry.text;
    view.steps.value = entry.item.steps;
    view.steer.value = entry.item.steer;
    if (entry.item.ended) {
      view.outcome.value = (
        failed: entry.item.failed,
        stopped: entry.item.stopped,
        durationMs: entry.item.durationMs,
      );
    }
    return view;
  }

  ItemView _view(BridgeItem item, int turn) =>
      ItemView(
          id: item.id,
          kind: item.kind,
          turn: turn,
          tool: item.tool,
          target: item.target,
          routine: item.routine,
          requestId: item.requestId,
          messageId: item.messageId,
          warning: item.warning,
          opening: item.opening,
        )
        ..steps.value = item.steps
        ..steer.value = item.steer
        ..render.value = item.render
        ..sent.value = item.sent;

  void _setTurns(List<BridgeTurn> read) {
    turns.value = read;
    queued.value = [
      for (final turn in read)
        if (turn.status == BridgeTurnStatus.queued) turn,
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
            kind: BridgeItemKind.assistantMessage,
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
    final tasks = items.value.lastWhere(
      (item) => item.kind == BridgeItemKind.taskList,
      orElse: () => ItemView(id: 0, kind: BridgeItemKind.taskList, turn: 0),
    );
    final running = turns.value.any(
      (t) => t.status == BridgeTurnStatus.running,
    );
    final names = running
        ? instancesOf(tasks.steps.value)
        : const <RunningInstance>[];
    if (!listEquals(names, runningInstances.value)) {
      runningInstances.value = names;
    }
    status.value = _requestsById.isNotEmpty
        ? RunStatus.waitingForYou
        : running
        ? RunStatus.running
        : RunStatus.idle;
  }

  void _receive(BridgeEvent event) {
    final held = _held;
    if (held != null &&
        event.kind != BridgeEventKind.fellBehind &&
        event.kind != BridgeEventKind.rolledBack) {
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
    if (event.kind == BridgeEventKind.agentChanged) {
      unawaited(_state.agents.agentChanged());
      unawaited(_readTitle());
      return;
    }
    if (event.kind == BridgeEventKind.fellBehind ||
        event.kind == BridgeEventKind.rolledBack) {
      unawaited(_reload());
      return;
    }
    if (event.sequence <= _sequence) return;
    switch (event.kind) {
      case BridgeEventKind.turnStarted ||
          BridgeEventKind.turnsChanged ||
          BridgeEventKind.turnCompleted ||
          BridgeEventKind.turnAborted:
        unawaited(_readTurns(ended: event.kind != BridgeEventKind.turnStarted));
        if (event.kind == BridgeEventKind.turnCompleted) {
          unawaited(_state.agents.turnEnded());
        }
      case BridgeEventKind.itemStarted:
        final view = _view(event.item!, event.turn ?? 0);
        _byId[view.id] = view;
        _setTurns(turns.value);
      case BridgeEventKind.contentDelta:
        final view = _byId[event.item!.id];
        if (view != null) view.text.value += event.text ?? '';
      case BridgeEventKind.itemUpdated:
        final view = _byId[event.item!.id];
        if (view != null) {
          view
            ..steps.value = event.item!.steps
            ..steer.value = event.item!.steer
            ..render.value = event.item!.render
            ..sent.value = event.item!.sent
            ..requestId = event.item!.requestId;
          items.value = [...items.value];
        }
      case BridgeEventKind.agentChanged:
        return;
      case BridgeEventKind.itemCompleted:
        if (event.item!.kind == BridgeItemKind.dynamicToolCall) {
          unawaited(readAgentChanges());
        }
        final view = _byId[event.item!.id];
        if (view != null) {
          view
            ..outcome.value = (
              failed: event.item!.failed,
              stopped: event.item!.stopped,
              durationMs: event.item!.durationMs,
            )
            ..text.value = event.text ?? view.text.value;
          items.value = [...items.value];
        }
      case BridgeEventKind.modelRequestCompleted:
        totals.value = totals.value.add(event.usage!);
        unawaited(readStatistics());
      case BridgeEventKind.threadChanged:
        unawaited(readHandoff());
        unawaited(_readTitle());
      case BridgeEventKind.requestOpened:
        _requestsById[event.request!.id] = event.request!;
      case BridgeEventKind.requestResolved:
        _requestsById.remove(event.requestId);
      case BridgeEventKind.fellBehind || BridgeEventKind.rolledBack:
        break;
    }
    _status();
  }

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
        unawaited(_readRepositories(session));
        final titleRead = ++_titleReads;
        final title = await session.title();
        if (_left) return;
        if (titleRead == _titleReads) sessionTitle.value = title;
        unawaited(readChanges());
        unawaited(readStatistics());
        unawaited(_state.loadStart());
      }
    } on Object catch (error) {
      if (!_left) {
        _state.notify(NoticeLevel.warning, 'Could not read the turns: $error');
      }
    }
  }

  Future<void> _readTitle() async {
    final session = _session;
    if (session == null) return;
    final titleRead = ++_titleReads;
    try {
      final title = await session.title();
      if (!_left && titleRead == _titleReads) sessionTitle.value = title;
    } on Object catch (error) {
      if (!_left) {
        _state.notify(NoticeLevel.warning, 'Could not read the title: $error');
      }
    }
  }

  void _replay(List<BridgeEvent> held, int after) {
    _held = null;
    for (final event in held) {
      if (event.sequence > after ||
          event.kind == BridgeEventKind.agentChanged) {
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
        _state.notify(NoticeLevel.warning, 'Could not reload the Chat: $error');
      }
    }
  }

  Future<void> _readRepositories(SessionBackend session) => _read(
    'the repositories',
    session.repositories,
    (value) => repositories.value = value,
  );
}
