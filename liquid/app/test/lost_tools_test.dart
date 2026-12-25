import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/session/session_state.dart';

import 'capabilities_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

const _title = 'This thread still reaches tools it lost';
const _background = BridgeThreadActivity(
  background: [
    BridgeBackgroundTask(
      id: 'b1',
      kind: .command,
      awaited: false,
      needsYou: false,
    ),
  ],
);
final _here = find.byKey(const Key('end work here'));
final _everywhere = find.byKey(const Key('end work everywhere'));
final _inMenu = find.byKey(const Key('end work'));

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
  testWidgets('a working thread that lost tools says that its queue still runs '
      'with them, and a click stops it and deletes the named messages', (
    tester,
  ) async {
    final session = _session([runningTurn(), _queued(2), _queued(3)]);
    final state = await showThread(tester, SetsHost(session: session));
    expectOne(find.text(_title));
    expectOne(
      find.text(
        'Its current work and the messages already queued run with the earlier '
        'tools.',
      ),
    );
    expectOne(
      find.descendant(
        of: _here,
        matching: find.text('Stop and delete 2 messages…'),
      ),
    );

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

  testWidgets('a thread without a loss shows no notice', (tester) async {
    final session = _session([runningTurn(), _queued(2)], lost: false);
    await showThread(tester, SetsHost(session: session));
    expectNone(find.text(_title));
  });

  testWidgets('a thread whose only work is a background task has the notice '
      'and the menu row, and its set waits', (tester) async {
    final session = _session([turnOf(1)]);
    session.current = snapshotOf(
      turns: session.turnList,
      activity: _background,
    );
    await showThread(tester, SetsHost(session: session));
    expectOne(find.text(_title));
    await tap(tester, picker);
    expectOne(
      find.text(
        'A change to Hiring waits until the current work finishes.\n'
        'The set can change once the current work finishes.',
      ),
    );
    await tap(tester, row('Everyday'));
    expect(session.calls.where((call) => call.startsWith('tools')), isEmpty);
    expectOne(inside(_inMenu, find.text('Stop…')));
    await tap(tester, _inMenu);
    await tap(tester, find.text('Stop'));
    expect(_ending(session), ['stop']);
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
    expectOne(find.text('The set can change once the current work finishes.'));
  });

  testWidgets('the host alone decides that a thread still reaches lost tools', (
    tester,
  ) async {
    final session = _session([turnOf(1)]);
    await showThread(tester, SetsHost(session: session));
    expectOne(find.text(_title));
    await tap(tester, picker);
    expectOne(_inMenu);
    expectNone(find.textContaining('Applies from'));
  });

  testWidgets('a turn still being prepared is work and no queued message', (
    tester,
  ) async {
    final preparing = turnOf(2, status: .queued, prompt: 'Go');
    final session = _session([turnOf(1), preparing]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, picker);
    expectOne(find.textContaining('once the current work finishes'));
    expectNone(find.textContaining('once no message is queued'));
    await tap(tester, _inMenu);
    expectOne(find.text('Nothing queued'));
    await tap(tester, find.text('Stop'));
    expect(_ending(session), ['stop']);
    expect(_said(state), [(NoticeLevel.info, 'Stopped “Screen applicants”')]);
  });

  testWidgets('a confirmed message that started meanwhile is told as stopped, '
      'and only what was deleted is counted', (tester) async {
    final session = _session([
      runningTurn(),
      for (var number = 2; number < 6; number++) _queued(number),
    ]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session.turnList = [
      turnOf(1),
      turnOf(2, startedMs: 1, endedMs: 2),
      turnOf(3, status: .aborted, startedMs: 3, endedMs: 4),
      turnOf(4, status: .aborted),
      _queued(5),
    ];
    await tap(tester, find.text('Stop and delete 4 messages'));
    expect(_ending(session), ['stop', 'cancel 5']);
    expect(_said(state), [
      (
        NoticeLevel.warning,
        'Stopped “Screen applicants” and deleted 1 queued message. 1 message '
            'in “Screen applicants” had already started: it was stopped, not '
            'deleted, and may have had effects. 1 message in “Screen '
            'applicants” had already run and may have had effects.',
      ),
    ]);
  });

  testWidgets('an unknown outcome is read again and told as it is then', (
    tester,
  ) async {
    const lost = 'The host closed the connection before it answered.';
    Future<(FakeSession, SessionState)> confirm(
      void Function(FakeSession session) prepare,
    ) async {
      final session = _session([runningTurn(), _queued(2)]);
      final state = await showThread(tester, SetsHost(session: session));
      await tap(tester, _here);
      prepare(session);
      await tap(tester, find.text('Stop and delete 1 message'));
      return (session, state);
    }

    final stopped = [turnOf(1, status: .aborted, startedMs: 1), _queued(2)];
    var (session, state) = await confirm(
      (session) => session
        ..failures['stop'] = lost
        ..current = snapshotOf(turns: stopped)
        ..turnList = stopped,
    );
    expect(_ending(session), ['stop', 'cancel 2']);
    expect(_said(state), [
      (
        NoticeLevel.info,
        'Stopped “Screen applicants” and deleted 1 queued message',
      ),
    ]);

    (session, state) = await confirm(
      (session) => session.failures['stop'] = lost,
    );
    expect(_ending(session), ['stop']);
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Could not stop “Screen applicants”. Nothing was deleted. $lost',
      ),
    ]);

    (session, state) = await confirm(
      (session) => session.failures
        ..['stop'] = lost
        ..['snapshot'] = lost,
    );
    expect(_ending(session), ['stop']);
    expect(_said(state), [
      (
        NoticeLevel.error,
        'It is unknown whether “Screen applicants” stopped. No queued message '
            'was deleted. $lost',
      ),
    ]);

    (session, state) = await confirm((session) {
      session
        ..failures['cancelQueued'] = lost
        ..whenCancelled = (() =>
            session.turnList = [stopped.first, turnOf(2, status: .aborted)]);
    });
    expect(_said(state), [
      (
        NoticeLevel.info,
        'Stopped “Screen applicants” and deleted 1 queued message',
      ),
    ]);

    (session, state) = await confirm((session) {
      session
        ..failures['cancelQueued'] = lost
        ..whenCancelled = (() => session.failures['turns'] = lost);
    });
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Stopped “Screen applicants”, but it is unknown whether 1 message '
            'still waits in its queue. $lost',
      ),
    ]);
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

  testWidgets('a message that stays, or came after the question, is told and '
      'the others still go', (tester) async {
    final session = _session([runningTurn(), _queued(2), _queued(3)]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session
      ..turnList = [...session.turnList, _queued(4)]
      ..failures['cancelQueued'] = 'Not now.';
    await tap(tester, find.text('Stop and delete 2 messages'));
    expect(_ending(session), ['stop', 'cancel 2', 'cancel 3']);
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Stopped “Screen applicants” and deleted 1 queued message, but 2 '
            'messages still wait in its queue until someone sends another one '
            'or deletes them. Not now.',
      ),
    ]);
  });

  testWidgets('a message someone else deleted first is not counted', (
    tester,
  ) async {
    final session = _session([runningTurn(), _queued(2)]);
    final state = await showThread(tester, SetsHost(session: session));
    await tap(tester, _here);
    session
      ..failures['cancelQueued'] = 'Turn 2 is not queued.'
      ..whenCancelled = (() =>
          session.turnList = [turnOf(1, status: .aborted, startedMs: 1)]);
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(session), ['stop', 'cancel 2']);
    expect(_said(state), [(NoticeLevel.info, 'Stopped “Screen applicants”')]);
  });

  testWidgets('the set menu offers the same where a change waits, and for a '
      'queue that is on hold', (tester) async {
    final lost = _session([runningTurn(), _queued(2)]);
    await showThread(tester, SetsHost(session: lost));
    await tap(tester, picker);
    expectOne(
      find.text(
        'A change to Hiring waits until the current work finishes.\n'
        'The set can change once the current work finishes.',
      ),
    );
    await tap(tester, _inMenu);
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(lost), ['stop', 'cancel 2']);

    final held = _session([
      turnOf(1),
      _queued(2),
      _queued(3, source: .completion),
    ], lost: false);
    await showThread(tester, SetsHost(session: held));
    expectNone(find.text(_title));
    await tap(tester, picker);
    expectOne(find.text('The set can change once no message is queued.'));
    await tap(tester, row('Everyday'));
    expect(held.calls.where((call) => call.startsWith('tools')), isEmpty);
    await tap(tester, _inMenu);
    expectOne(find.textContaining('Results of background tasks'));
    await tap(tester, find.text('Stop and delete 1 message'));
    expect(_ending(held), ['stop', 'cancel 2', 'cancel 3']);
  });

  testWidgets('Capabilities names the threads that still reach what a set '
      'lost, on every host, and one click ends them all', (tester) async {
    final here = _session([runningTurn(), _queued(2)]);
    final there = _session([runningTurn()], id: 'thread-9');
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
    expectOne(
      find.text(
        '2 threads still reach tools they lost. Their current work and the '
        'messages already queued run with the earlier tools.',
      ),
    );
    await tap(tester, _everywhere);
    expectOne(find.text('Night shift'));
    expectOne(find.text('1 queued message'));
    expectOne(find.text('Nothing queued'));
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

  testWidgets('a thread that cannot be read is named and the others can be '
      'ended', (tester) async {
    final (state, sessions) = await several(
      tester,
      {
        'Ads': [runningTurn(), _queued(2)],
        'Books': [runningTurn()],
      },
      unreadable: {'Books'},
    );
    expectOne(find.text('Could not be read'));
    expectOne(find.textContaining('Its host is gone.'));
    await tap(tester, find.text('Stop 1 thread and delete 1 message'));
    expect(_ending(sessions['Ads']!), ['stop', 'cancel 2']);
    expect(_ending(sessions['Books']!), isEmpty);
    expect(_said(state), [
      (
        NoticeLevel.error,
        'Could not read “Books”, which goes on with its earlier tools. '
            'Stopped “Ads” and deleted 1 queued message.',
      ),
    ]);
  });

  testWidgets('threads that cannot be read at all offer nothing to stop', (
    tester,
  ) async {
    final (state, _) = await several(
      tester,
      {
        'Ads': [runningTurn()],
      },
      unreadable: {'Ads'},
    );
    expectOne(find.text('Nothing can be stopped now'));
    expectNone(find.widgetWithText(DangerButton, 'Stop'));
    await key(tester, .escape);
    expect(_said(state), isEmpty);
  });
}
