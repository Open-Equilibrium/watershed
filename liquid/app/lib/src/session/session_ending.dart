part of 'session_state.dart';

typedef ThreadAt = ({
  String? address,
  String root,
  String thread,
  String title,
});

typedef ThreadQueue = ({ThreadAt at, Set<int> messages, Set<int> results});

extension ThreadsAt on ThreadSession {
  ThreadAt get place => (
    address: address,
    root: root!,
    thread: key.thread,
    title: sessionTitle.value ?? '',
  );
}

extension SessionEnding on SessionState {
  List<ThreadAt> get reachingLostTools => [
    for (final HostThread(:address, :root, :thread) in recent.value)
      if (thread.reachesLost && answers(address))
        (address: address, root: root, thread: thread.id, title: thread.title),
  ];

  Future<List<ThreadQueue>> queuesOf(List<ThreadAt> places) => Future.wait([
    for (final at in places)
      _within(at, (session) async {
        final queued = _queuedIn(await session.turns());
        bool isResult(BridgeTurn turn) => turn.queued?.source == .completion;
        return (
          at: at,
          messages: {
            for (final turn in queued)
              if (!isResult(turn)) turn.number,
          },
          results: {
            for (final turn in queued)
              if (isResult(turn)) turn.number,
          },
        );
      }),
  ]);

  Future<void> endWork(List<ThreadQueue> queues) async {
    final ended = await Future.wait(queues.map(_end));
    final threads = ended.nonNulls.toList();
    if (threads.isNotEmpty) {
      final messages = threads.fold(0, (sum, deleted) => sum + deleted);
      final all = '${threads.length} threads';
      notify(
        .info,
        [
          'Stopped ${queues.length == 1 ? _nameOf(queues.single) : all}',
          if (messages > 0) 'deleted ${plural(messages, 'queued message')}',
        ].join(' and '),
      );
    }
    for (final address in {for (final queue in queues) queue.at.address}) {
      unawaited(loadThreadsOf(address));
    }
  }

  List<BridgeTurn> _queuedIn(List<BridgeTurn> turns) => [
    for (final turn in turns)
      if (turn.status == .queued) turn,
  ];

  String _nameOf(ThreadQueue queue) =>
      queue.at.title.isEmpty ? 'the thread' : '“${queue.at.title}”';

  Future<int?> _end(ThreadQueue queue) async {
    final name = _nameOf(queue);
    var stopped = false;
    final known = {...queue.messages, ...queue.results};
    var left = known.length;
    Object? problem;
    try {
      await _within(queue.at, (session) async {
        await session.stop();
        stopped = true;
        final queued = _queuedIn(await session.turns());
        left = queued.length;
        for (final BridgeTurn(:number) in queued) {
          if (!known.contains(number)) continue;
          try {
            await session.cancelQueued(number);
            left--;
          } on Object catch (error) {
            problem ??= error;
          }
        }
      });
    } on Object catch (error) {
      problem ??= error;
    }
    final reason = switch (problem) {
      null => '',
      final Object thrown => ' ${messageOf(thrown)}',
    };
    if (!stopped) {
      notify(.error, 'Could not stop $name. Nothing was deleted.$reason');
      return null;
    }
    if (left > 0) {
      final waits = left == 1 ? 'waits' : 'wait';
      notify(
        .error,
        'Stopped $name, but ${plural(left, 'message')} still $waits in its '
        'queue until someone sends another one or deletes '
        '${left == 1 ? 'it' : 'them'}.$reason',
      );
      return null;
    }
    return queue.messages.length;
  }

  Future<T> _within<T>(
    ThreadAt at,
    Future<T> Function(SessionBackend session) use,
  ) async {
    final shown = [
      for (final SessionState(:thread) in (main ?? this).together)
        if (thread.key.thread == at.thread && thread.address == at.address)
          ?thread._session,
    ].firstOrNull;
    if (shown != null) {
      final release = shown.hold();
      return use(shown).whenComplete(release);
    }
    final opened = await _connected(at.address).open(at.root, at.thread);
    return use(opened).whenComplete(opened.close);
  }
}
