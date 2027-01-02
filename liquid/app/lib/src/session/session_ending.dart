part of 'session_state.dart';

typedef ThreadAt = ({
  String? address,
  String environment,
  String root,
  String thread,
  String title,
});

typedef ThreadQueue = ({ThreadAt at, Set<int> messages, Set<int> results});

typedef UnreadThread = ({ThreadAt at, Object error});

typedef ThreadQueues = ({List<ThreadQueue> read, List<UnreadThread> unread});

extension ThreadsAt on ThreadSession {
  ThreadAt get place => (
    address: address,
    environment: key.environment!,
    root: root!,
    thread: key.thread,
    title: sessionTitle.value ?? '',
  );

  int get queuedMessages => _queuedIn(queued.value).length;
}

List<BridgeTurn> _queuedIn(List<BridgeTurn> turns) => [
  for (final turn in turns)
    if (turn.queued != null) turn,
];

bool _begun(BridgeTurn turn) =>
    turn.queued == null && (turn.status != .aborted || turn.startedMs != null);

bool _atWork(BridgeSnapshot now) =>
    now.requests.isNotEmpty ||
    now.activity.background.isNotEmpty ||
    now.turns.any(
      (turn) =>
          turn.status == .running ||
          turn.status == .queued && turn.queued == null,
    );

String threadName(ThreadAt at) =>
    at.title.isEmpty ? 'the thread' : '“${at.title}”';

class _Ended(final ThreadAt at) {
  bool? stopped;
  int deleted = 0;
  int begun = 0;
  int ran = 0;
  int left = 0;
  int unsure = 0;
  Object? problem;

  bool get whole => stopped == true && left == 0 && unsure == 0;

  String get _reason => switch (problem) {
    null => '',
    final Object thrown => ' ${messageOf(thrown)}',
  };

  String get remains {
    final name = threadName(at);
    if (stopped == null) {
      return 'It is unknown whether $name stopped. No queued message was '
          'deleted.$_reason';
    }
    if (stopped == false) {
      return 'Could not stop $name. Nothing was deleted.$_reason';
    }
    final done = [
      'Stopped $name',
      if (deleted > 0) 'deleted ${plural(deleted, 'queued message')}',
    ].join(' and ');
    final (waits, them) = left == 1 ? ('waits', 'it') : ('wait', 'them');
    return [
          if (left > 0)
            '$done, but ${plural(left, 'message')} still $waits in its queue '
                'until someone sends another one or deletes $them.',
          if (unsure > 0)
            '${left > 0 ? 'It' : '$done, but it'} is unknown whether '
                '${plural(unsure, 'message')} still '
                '${unsure == 1 ? 'waits' : 'wait'} in its queue.',
        ].join(' ') +
        _reason;
  }

  Iterable<String> get effects sync* {
    if (begun > 0) {
      final (was, it) = begun == 1 ? ('was', 'it') : ('were', 'they');
      yield '${plural(begun, 'message')} in ${threadName(at)} had already '
          'started: $it $was stopped, not deleted, and may have had effects.';
    }
    if (ran > 0) {
      yield '${plural(ran, 'message')} in ${threadName(at)} had already run and '
          'may have had effects.';
    }
  }
}

extension SessionEnding on SessionState {
  List<ThreadAt> get reachingLostTools => [
    for (final HostThread(:address, :environment, :root, :thread)
        in recent.value)
      if (thread.reachesLost && answers(address))
        (
          address: address,
          environment: environment,
          root: root,
          thread: thread.id,
          title: thread.title,
        ),
  ];

  Future<ThreadQueues> queuesOf(List<ThreadAt> places) async {
    final read = <ThreadQueue>[];
    final unread = <UnreadThread>[];
    await Future.wait([
      for (final at in places)
        _within(at, (session) => session.turns()).then<void>((turns) {
          final queued = _queuedIn(turns);
          bool isResult(BridgeTurn turn) => turn.queued?.source == .completion;
          read.add((
            at: at,
            messages: {
              for (final turn in queued)
                if (!isResult(turn)) turn.number,
            },
            results: {
              for (final turn in queued)
                if (isResult(turn)) turn.number,
            },
          ));
        }, onError: (Object error) => unread.add((at: at, error: error))),
    ]);
    int order(ThreadAt a, ThreadAt b) =>
        places.indexOf(a).compareTo(places.indexOf(b));
    return (
      read: read..sort((a, b) => order(a.at, b.at)),
      unread: unread..sort((a, b) => order(a.at, b.at)),
    );
  }

  Future<void> endWork(ThreadQueues queues) async {
    final ended = await Future.wait(queues.read.map(_end));
    final whole = ended.where((thread) => thread.whole).toList();
    final deleted = whole.fold(0, (sum, thread) => sum + thread.deleted);
    final remains = [
      for (final thread in ended)
        if (!thread.whole) thread.remains,
      for (final (:at, error: _) in queues.unread)
        'Could not read ${threadName(at)}, which goes on with its earlier '
            'tools.',
    ];
    final effects = [for (final thread in ended) ...thread.effects];
    final done = whole.isEmpty
        ? null
        : [
            'Stopped ${whole.length == 1 ? threadName(whole.single.at) : '${whole.length} threads'}',
            if (deleted > 0) 'deleted ${plural(deleted, 'queued message')}',
          ].join(' and ');
    notify(
      remains.isNotEmpty
          ? .error
          : effects.isNotEmpty
          ? .warning
          : .info,
      remains.isEmpty && effects.isEmpty
          ? done!
          : [...remains, if (done != null) '$done.', ...effects].join(' '),
    );
    for (final address in {for (final queue in queues.read) queue.at.address}) {
      unawaited(loadThreadsOf(address));
    }
  }

  Future<_Ended> _end(ThreadQueue queue) async {
    final ended = _Ended(queue.at);
    try {
      await _within(queue.at, (session) => _endIn(session, queue, ended));
    } on Object catch (error) {
      ended.stopped ??= false;
      ended.problem ??= error;
    }
    return ended;
  }

  Future<void> _endIn(
    SessionBackend session,
    ThreadQueue queue,
    _Ended ended,
  ) async {
    Future<List<BridgeTurn>?> read() async {
      try {
        return await session.turns();
      } on Object catch (error) {
        ended.problem ??= error;
        return null;
      }
    }

    try {
      await session.stop();
      ended.stopped = true;
    } on Object catch (error) {
      ended.problem = error;
      if (!session.outcomeUnknown(error)) {
        ended.stopped = false;
        return;
      }
      try {
        ended.stopped = !_atWork(await session.snapshot());
      } on Object {
        return;
      }
      if (ended.stopped == false) return;
      ended.problem = null;
    }

    final known = {...queue.messages, ...queue.results};
    var turns = await read();
    if (turns == null) {
      ended.unsure = known.length;
      return;
    }
    final deleted = <int>{};
    final failed = <int, Object>{};
    for (final BridgeTurn(:number) in _queuedIn(turns)) {
      if (!known.contains(number)) continue;
      try {
        await session.cancelQueued(number);
        deleted.add(number);
      } on Object catch (error) {
        failed[number] = error;
      }
    }
    if (failed.isNotEmpty) {
      ended.problem = failed.values.first;
      final now = await read();
      if (now == null) {
        ended.unsure = failed.values.where(session.outcomeUnknown).length;
      } else {
        turns = now;
        final waiting = {for (final turn in _queuedIn(now)) turn.number};
        final begun = {
          for (final turn in now)
            if (_begun(turn)) turn.number,
        };
        deleted.addAll([
          for (final MapEntry(key: number, value: error) in failed.entries)
            if (session.outcomeUnknown(error) &&
                !waiting.contains(number) &&
                !begun.contains(number))
              number,
        ]);
        if (!failed.keys.any(waiting.contains)) ended.problem = null;
      }
    }
    ended
      ..deleted = deleted.where(queue.messages.contains).length
      ..left =
          _queuedIn(turns)
              .where((turn) => !deleted.contains(turn.number))
              .length -
          ended.unsure;
    for (final turn in turns) {
      if (!known.contains(turn.number) || !_begun(turn)) continue;
      turn.status == .completed ? ended.ran++ : ended.begun++;
    }
  }

  Future<T> _within<T>(
    ThreadAt at,
    Future<T> Function(SessionBackend session) use,
  ) async {
    final host = liveHost(at.address, at.environment);
    final shown = [
      for (final SessionState(:thread) in (main ?? this).together)
        if (thread.key == (environment: at.environment, thread: at.thread) &&
            thread.address == at.address)
          ?thread._session,
    ].firstOrNull;
    if (shown != null) {
      final release = shown.hold();
      return use(shown).whenComplete(release);
    }
    final opened = await host.open(at.root, at.thread);
    return use(opened).whenComplete(opened.close);
  }
}
