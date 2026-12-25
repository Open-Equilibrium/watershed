import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'capabilities_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

const _title = 'This thread still reaches tools it lost';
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

  testWidgets('a thread without a loss, and an idle one without a queue, show '
      'no notice', (tester) async {
    for (final session in [
      _session([runningTurn(), _queued(2)], lost: false),
      _session([turnOf(1)]),
    ]) {
      await showThread(tester, SetsHost(session: session));
      expectNone(find.text(_title));
    }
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
        'Stopped “Screen applicants”, but 2 messages still wait in its queue '
            'until someone sends another one or deletes them. Not now.',
      ),
    ]);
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
}
