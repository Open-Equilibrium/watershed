import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'capabilities_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';
import 'steps_kit.dart';

const _title = 'This thread still reaches tools it lost';
const _background = BridgeThreadActivity(
  background: [
    BackgroundTask(id: 'b1', kind: .command, awaited: false, needsYou: false),
  ],
);
final _here = find.byKey(const Key('end work here'));
final _everywhere = find.byKey(const Key('end work everywhere'));

BridgeTurn _queued(int number, {BridgeQueuedSource source = .user}) => turnOf(
  number,
  status: .queued,
  prompt: 'Next $number',
  queued: BridgeQueuedMessage(
    source: source,
    files: const [],
    hasContext: false,
  ),
);

FakeSession _session(
  List<BridgeTurn> turns, {
  String id = 'thread-1',
  bool lost = true,
}) => FakeSession(id: id)
  ..current = snapshotOf(turns: turns)
  ..turnList = turns
  ..sessionTitle = 'Screen applicants'
  ..tools = toolsOf(set: 'set-hiring', pending: lost, reachesLost: lost);

List<String> _ending(FakeSession session) => [
  for (final call in session.calls)
    if (call == 'stop' || call.startsWith('cancel ')) call,
];

List<(NoticeLevel, String)> _said(SessionState state) => [
  for (final notice in state.notices.value) (notice.level, notice.text),
];

void main() {
  testWidgets('stop confirmation belongs to the original host', (tester) async {
    SetsHost machine(String environment, String title) =>
        SetsHost(session: _session([runningTurn(), _queued(2)]))
          ..environment = environment
          ..threadList = [
            threadOf('thread-1', title: title, reachesLost: true),
          ];
    final state = SessionState(SetsHost());
    addTearDown(state.dispose);
    final old = machine('first', 'Screen applicants');
    await state.addHost('studio', old);
    await state.loadStart();
    await CapsKit().show(tester, session: state);
    await tap(tester, _everywhere);
    expectOne(find.text('Stop and delete 1 message?'));
    final replacement = machine('second', 'Publish notes');
    await state.addHost('studio', replacement);
    await tester.pumpAndSettle();
    expect(state.environmentOf('studio'), 'second');
    final confirm = find.text('Stop and delete 1 message');
    await tap(tester, confirm);
    expect(_ending(replacement.session), isEmpty);
    expectOne(find.text('Stop and delete 1 message?'));
    await tap(tester, confirm);
    expect(_ending(replacement.session), isNotEmpty);
  });

  testWidgets('a working thread that lost tools says that its queue still runs '
      'with them, and a click stops it and deletes the named messages', (
    tester,
  ) async {
    final session = _session([runningTurn(), _queued(2), _queued(3)]);
    final state = await showThread(tester, SetsHost(session: session));
    expectTexts([
      _title,
      'Its current work and the messages already queued run with the earlier '
          'tools.',
    ]);
    expectOne(inside(_here, find.text('Stop and delete 2 messages…')));

    for (final leave in [
      () => tap(tester, find.text('Cancel')),
      () => key(tester, .escape),
      () async {
        await tester.tapAt(const Offset(4, 4));
        await tester.pumpAndSettle();
      },
    ]) {
      await tap(tester, _here);
      expectOne(find.text('Stop and delete 2 messages?'));
      await leave();
      expectNone(find.text('Stop and delete 2 messages?'));
      expect(_ending(session), isEmpty);
    }

    await tap(tester, _here);
    await tap(tester, find.text('Stop and delete 2 messages'));
    expect(_ending(session), ['stop', 'cancel 2', 'cancel 3']);
    expect(_said(state), [
      (
        NoticeLevel.info,
        'Stopped “Screen applicants” and deleted 2 queued messages',
      ),
    ]);

    session
      ..tools = toolsOf(set: 'set-hiring')
      ..emit(event(.agentChanged, 0));
    await tester.pumpAndSettle();
    expectNone(find.text(_title));
  });

  testWidgets('an idle thread that lost tools promises no next message', (
    tester,
  ) async {
    await showThread(tester, SetsHost(session: _session([turnOf(1)])));
    await tap(tester, picker);
    expectNone(find.textContaining('Applies from'));
  });

  testWidgets('a background task alone keeps the set of a thread as it is', (
    tester,
  ) async {
    final session = _session([turnOf(1)], lost: false);
    session.current = snapshotOf(
      turns: session.turnList,
      activity: _background,
    );
    await showThread(tester, SetsHost(session: session));
    expectNone(find.text(_title));
    await tap(tester, picker);
    expectNone(row('Everyday'));
    expectOne(mentioning(['change', 'work finishes']));
  });

  testWidgets('a stop that fails deletes nothing and says so', (tester) async {
    final session = _session([runningTurn(), _queued(2)])
      ..failures['stop'] = 'The agent host is busy.';
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(session), ['stop']);
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Could not stop “Screen applicants”. Nothing was deleted. '
            'The agent host is busy.',
      ),
    ]);
    expectOne(find.text(_title));
  });

  testWidgets('a refused stop deletes nothing although nothing runs', (
    tester,
  ) async {
    final session = _session([turnOf(1), _queued(2)])
      ..failures['stop'] = 'The agent host is busy.';
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(session), ['stop']);
    expect(_said(state).single.$1, NoticeLevel.error);
  });

  testWidgets('Capabilities names the threads that still reach what a set '
      'lost, on every host, and one click ends them all', (tester) async {
    final here = _session([runningTurn(), _queued(2)]);
    final there = _session([
      runningTurn(),
      turnOf(2, status: .queued, prompt: 'Go'),
    ], id: 'thread-9');
    final studio = SetsHost(session: there)
      ..environment = 'env-studio'
      ..threadRoots['thread-9'] = acmeRoot
      ..threadList = [threadOf('thread-9', title: 'Night shift')];
    final host = SetsHost(session: here)
      ..threadList = [threadOf('thread-1', title: 'Screen applicants')];
    final state = SessionState(host);
    addTearDown(state.dispose);
    await state.addHost('studio', studio);
    await state.loadStart();
    await CapsKit().show(tester, session: state);
    expectNone(_everywhere);

    for (final (at, title) in [
      (host, 'Screen applicants'),
      (studio, 'Night shift'),
    ]) {
      final id = at.threadList.single.id;
      at
        ..threadList = [threadOf(id, title: title, reachesLost: true)]
        ..announceAgentChange();
      await tester.pumpAndSettle();
    }
    expectText(
      '2 threads still reach tools they lost. Their current work and the '
      'messages already queued run with the earlier tools.',
    );
    await tap(tester, _everywhere);
    expectTexts(['Night shift', '1 queued message', 'Nothing queued']);
    await tap(tester, find.text('Stop 2 threads and delete 1 message'));
    expect(_ending(here), ['stop', 'cancel 2']);
    expect(_ending(there), ['stop']);
    expect(here.closed && there.closed, isTrue);
  });

  Future<(SessionState, Map<String, FakeSession>)> several(
    WidgetTester tester,
    Map<String, List<BridgeTurn>> threads, {
    Set<String> unreadable = const {},
  }) async {
    final host = SetsHost()
      ..threadList = [
        for (final title in threads.keys)
          threadOf(title, title: title, reachesLost: true),
      ];
    final sessions = {
      for (final MapEntry(key: title, value: turns) in threads.entries)
        title: _session(turns, id: title),
    };
    host.sessions.addAll(sessions);
    for (final title in unreadable) {
      sessions[title]!.failures['turns'] = 'Its host is gone.';
    }
    for (final title in threads.keys) {
      host.threadRoots[title] = acmeRoot;
    }
    final state = SessionState(host);
    addTearDown(state.dispose);
    await state.loadStart();
    await CapsKit().show(tester, session: state);
    await tap(tester, _everywhere);
    return (state, sessions);
  }

  testWidgets('one statement closes several threads and names first what still '
      'reaches lost tools', (tester) async {
    final (state, sessions) = await several(tester, {
      'Ads': [runningTurn(), _queued(2)],
      'Books': [runningTurn(), _queued(2)],
      'Calls': [runningTurn()],
    });
    sessions['Books']!.failures['stop'] = 'Busy.';
    await tap(tester, find.text('Stop 3 threads and delete 2 messages'));
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Could not stop “Books”. Nothing was deleted. Busy. Stopped 2 threads '
            'and deleted 1 queued message.',
      ),
    ]);
  });

  testWidgets('a confirmed message that started meanwhile is told as stopped', (
    tester,
  ) async {
    final session = _session([runningTurn(), _queued(2)]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session.turnList = [turnOf(2, status: .aborted, startedMs: 1)];
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_said(state), [
      (
        NoticeLevel.warning,
        'Stopped “Screen applicants”. 1 message in “Screen applicants” had '
            'already started: it was stopped, not deleted, and may have had '
            'effects.',
      ),
    ]);
  });

  testWidgets('a refused delete of a vanished message counts none', (
    tester,
  ) async {
    final session = _session([runningTurn(), _queued(2)]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session
      ..failures['cancelQueued'] = 'Turn 2 is not queued.'
      ..whenCancelled = (() => session.turnList = []);
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_said(state), [(NoticeLevel.info, 'Stopped “Screen applicants”')]);
  });

  testWidgets('a stop that did not happen deletes nothing', (tester) async {
    for (final (first, failure) in [
      (runningTurn(), 'The host closed the connection before it answered.'),
      (turnOf(1), 'The agent host is busy.'),
    ]) {
      final session = _session([first, _queued(2)])..failures['stop'] = failure;
      await showThread(tester, SetsHost(session: session));
      await tap(tester, _here);
      await tap(tester, find.text('Stop and delete 1 message'));
      expect(_ending(session), ['stop']);
    }
  });

  testWidgets('the confirmed messages and waiting results are deleted, not '
      'what came after the question', (tester) async {
    final session = _session([
      runningTurn(),
      _queued(2),
      _queued(3, source: .completion),
    ]);
    await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session.turnList = [...session.turnList, _queued(4)];
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(session), ['stop', 'cancel 2', 'cancel 3']);
  });

  testWidgets('a thread that cannot be read does not hold up the others', (
    tester,
  ) async {
    final (_, sessions) = await several(
      tester,
      {
        'Ads': [runningTurn(), _queued(2)],
        'Books': [runningTurn()],
      },
      unreadable: {'Books'},
    );
    await tap(tester, find.text('Stop 1 thread and delete 1 message'));
    expect(_ending(sessions['Ads']!), ['stop', 'cancel 2']);
  });
}
