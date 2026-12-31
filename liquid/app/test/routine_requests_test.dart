import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_ask.dart';
import 'package:liquid/src/agent/agent_cards.dart';
import 'package:liquid/src/agent/routine_request_card.dart';
import 'package:liquid/src/agent/routine_requests.dart';
import 'package:liquid/src/agent/scheduled_tasks_pane.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/routine_requests.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _thread = 'thread-scribe';
const _title = 'Add routine “Morning news”?';
const _unconfirmed =
    'Mac Mini did not confirm the routine. It may already exist and run as '
    'scheduled.';
const _only =
    'Check again never creates the routine a second time. Declining deletes '
    'nothing.';
const _studio = 'studio';
const _answers = [
  'Decline',
  'Decline…',
  'Check again',
  'Add',
  'Keep as is',
  'Close request',
];
const _added = 'Added on Mac Mini, Weekdays at 07:30 · Routine “Morning news”';

class _Chat(
  final WidgetTester tester,
  final CoreKit kit,
  final FakeAgentHost host,
  final SessionState state,
) {
  CoreWorkspace get core => kit.core;

  WorkspaceState get workspace => kit.workspace;

  BridgeRoutineRequest get request =>
      core.now((bridge) => bridge.routineRequests()).single;

  void recorded({bool declined = false}) =>
      core.answers['routine_requests'] = [_tried(request, declined: declined)];

  void closed() => core.answers['routine_requests'] = <BridgeRoutineRequest>[];

  Future<void> later() async {
    await tester.pump(routineCheck);
    await tester.pumpAndSettle();
  }

  int called(String call) =>
      host.calls.where((known) => known == '$call routine').length;
}

BridgeRoutineRequest _tried(
  BridgeRoutineRequest request, {
  bool declined = false,
  String? id,
  String? host,
}) => BridgeRoutineRequest(
  id: id ?? request.id,
  host: host ?? request.host,
  thread: request.thread,
  title: request.title,
  prompt: request.prompt,
  schedule: request.schedule,
  askedMs: request.askedMs,
  declined: declined,
  unsettled: true,
  damaged: false,
);

extension on CoreWorkspace {
  void asks({
    String title = 'Morning news',
    String text = 'Collect the news.',
    String thread = _thread,
    String? once,
  }) => agent(
    'routine add',
    {
      'title': title,
      'text': text,
      if (once != null)
        'once': once
      else ...{
        'at': '07:30',
        'on': 'mon,tue,wed,thu,fri',
      },
    },
    thread: thread,
    host: fakeEnvironment,
    profile: 'agent-scribe',
  );
}

FakeAgentHost _host() {
  final host = FakeAgentHost(session: FakeSession(id: _thread))
    ..agentList = [agentOf('scribe', thread: _thread)]
    ..threadList = [threadOf(_thread, title: 'Scribe')];
  host.session
    ..current = snapshotOf(
      transcript: [userMessage(1, 'Plan the trip'), reply(1, 'Looking.')],
    )
    ..chosen = choiceOf('claude-opus-5-5');
  return host;
}

Future<_Chat> _chat(
  WidgetTester tester, {
  String text = 'Collect the news.',
  String title = 'Morning news',
  String? once,
  bool asks = true,
  bool tried = false,
  bool declined = false,
  BridgeRoutineOutcome? found,
  BridgeRoutineStanding standing = .ready,
}) async {
  tester.platformDispatcher.accessibilityFeaturesTestValue =
      const FakeAccessibilityFeatures(disableAnimations: true);
  addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
  final host = _host()..routineStandingNow = standing;
  if (found != null) host.routineOutcomes['check'] = found;
  final state = SessionState(host)..clock = () => DateTime(2099, 12, 1, 10);
  await tester.pump();
  await state.openThread(_thread, root: acmeRoot);
  final kit = CoreKit();
  final chat = _Chat(tester, kit, host, state);
  await kit.show(
    tester,
    [],
    session: state,
    before: () {
      kit.core.allowAgent(
        thread: _thread,
        host: fakeEnvironment,
        profile: 'agent-scribe',
        role: canView,
      );
      if (asks) kit.core.asks(title: title, text: text, once: once);
      if (tried) chat.recorded(declined: declined);
    },
  );
  return chat;
}

String _named(String text) => text.replaceAll('Mac Mini', 'This Mac');

Finder _says(String text) => find.text(_named(text));

Finder _button(String label) => find.byWidgetPredicate(
  (shown) =>
      shown is PrimaryButton && shown.label == label ||
      shown is SecondaryButton && shown.label == label,
);

bool _on(WidgetTester tester, String label) =>
    switch (tester.widget(_button(label))) {
      PrimaryButton(:final onPressed) ||
      SecondaryButton(:final onPressed) => onPressed != null,
      _ => false,
    };

Future<void> _cutOff(WidgetTester tester, _Chat chat) async {
  chat.state.failHost(null, 'The connection ended.');
  await tester.pumpAndSettle();
}

Future<void> _scheduledTasks(WidgetTester tester, SessionState state) async {
  state.taskAsked.value = (address: 'none', task: 'none');
  await tester.pumpAndSettle();
}

void _claims(_Chat chat, String? text) {
  expect(chat.state.notices.value, isEmpty);
  if (text == null) {
    expectNone(find.textContaining('Could not'));
  } else {
    expectOne(find.text(text));
  }
}

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  testWidgets(
    'damage shows readable facts in Chat and unknown delivery under Scheduled tasks',
    (tester) async {
      final chat = await _chat(tester);
      final request = chat.request;
      BridgeRoutineRequest damaged(bool lost) => BridgeRoutineRequest(
        id: lost ? 'lost' : request.id,
        host: lost ? '' : request.host,
        thread: lost ? '' : request.thread,
        title: lost ? '' : request.title,
        prompt: '',
        schedule: lost ? null : request.schedule,
        askedMs: lost ? 0 : request.askedMs,
        declined: false,
        unsettled: lost,
        damaged: true,
      );
      chat.workspace.agentWork.routines.value = [damaged(false), damaged(true)];
      await tester.pumpAndSettle();
      expectOne(mentioning(['Morning news', 'damaged']));
      expectOne(find.text('Weekdays at 07:30'));
      expectOne(find.textContaining('Nothing was sent.'));
      expectNone(_button('Add'));
      expectOne(_button('Dismiss'));
      chat.state.notices.value.last.open!();
      await tester.pumpAndSettle();
      Finder scheduled(Finder what) =>
          find.descendant(of: find.byType(ScheduledTasksPane), matching: what);
      expectOne(scheduled(find.text('A routine request is damaged')));
      expectOne(
        scheduled(find.textContaining('may exist and run as scheduled')),
      );
      expectNone(scheduled(find.textContaining('Nothing was sent.')));
      expectNone(scheduled(_button('Decline')));
      expectOne(scheduled(_button('Dismiss')));
      expect(chat.called('add'), 0);
    },
  );

  testWidgets('a waiting request shows who asks, the whole prompt with hidden '
      'characters spelled out, its times, host and permissions', (
    tester,
  ) async {
    final chat = await _chat(
      tester,
      title: 'Morning\u200Bnews',
      text:
          '${'Read the feeds.\n' * 1248}Write <U+202E>.\n'
          'news\u2800today\u202E.md',
    );
    for (final text in [
      'Add this routine?',
      'Morning<U+200B>news',
      'Prompt · 19,998 characters, 2 hidden characters spelled out',
      'Weekdays at 07:30',
      'Mac Mini',
      'Full access, unattended: each run can change files and run commands '
          'without asking you. Liquid cannot verify who sent the request.',
    ]) {
      expectOne(
        find.descendant(of: find.byType(AgentAskCard), matching: _says(text)),
      );
    }
    final prompt = find.byKey(const Key('ask prompt'));
    final scroll = tester.state<ScrollableState>(
      inside(prompt, find.byType(Scrollable)).first,
    );
    for (var steps = 0; steps < 12; steps++) {
      scroll.position.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
    }
    expectOne(find.textContaining('news<U+2800>today<U+202E>.md'));
    expectOne(
      find.descendant(
        of: find.byType(AgentAskCard),
        matching: find.byIcon(LucideIcons.triangleAlert),
      ),
    );
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, true));
    expect(chat.called('add'), 0);
  });

  testWidgets('the keyboard scrolls the prompt and adds, and a screen reader '
      'hears the prompt and the result', (tester) async {
    final semantics = tester.ensureSemantics();
    final chat = await _chat(tester, text: 'Read the feeds.\n' * 100);
    final prompt = find.byKey(const Key('ask prompt'));
    await tabTo(tester, prompt);
    await tester.sendKeyEvent(.pageDown);
    await tester.pumpAndSettle();
    final scroll = tester.state<ScrollableState>(
      find.descendant(of: prompt, matching: find.byType(Scrollable)).first,
    );
    expect(scroll.position.pixels, greaterThan(0));
    expectOne(find.bySemanticsLabel('Prompt'));

    chat
      ..host.routineOutcomes['add'] = .added
      ..closed();
    await tabTo(tester, _button('Decline'));
    await repeatOn(tester, _button('Add'));
    expect(chat.called('add'), 0);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(chat.called('add'), 1);
    expect(tester.getSemantics(_says(_added)), isSemantics(isLiveRegion: true));
    semantics.dispose();
  });

  testWidgets('Add sends once, turns both buttons off until the host answers, '
      'and leaves a line', (tester) async {
    final chat = await _chat(tester);
    final gate = chat.host.gates['add routine'] = Completer<void>();
    chat.host.routineOutcomes['add'] = .added;
    await press(tester, _button('Add'));
    await tester.tap(_button('Add'));
    await tester.pumpAndSettle();
    expectOne(_says('Adding to Mac Mini…'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (false, false));
    await chat.later();
    expect(chat.called('add'), 1);

    chat.closed();
    gate.complete();
    await tester.pumpAndSettle();
    expectNone(find.byType(AgentAskCard));
    expectOne(_says(_added));
  });

  testWidgets('a double click answers only the request it began on', (
    tester,
  ) async {
    final chat = await _chat(tester);
    chat.core.asks(title: 'Evening news');
    await chat.workspace.agentWork.readRoutines();
    await tester.pumpAndSettle();
    await tester.pump(answerStands);
    final [first, second] = chat.core.now((core) => core.routineRequests());
    final at = tester.getCenter(find.bySemanticsLabel('Add: ${second.title}'));
    chat
      ..host.routineOutcomes['add'] = .added
      ..core.answers['routine_requests'] = [first];
    await tapAt(tester, at);
    expectOne(find.byType(AgentAskCard));
    final moved = tester.getCenter(
      find.bySemanticsLabel('Add: ${first.title}'),
    );
    expect((moved - at).distance, lessThan(40));
    await tapAt(tester, at);
    expect(chat.called('add'), 1);

    await tester.pump(answerStands);
    chat.closed();
    await tapAt(tester, at);
    expect(chat.called('add'), 2);
  });

  testWidgets('a request that cannot be added says why and keeps Decline', (
    tester,
  ) async {
    final chat = await _chat(tester);
    for (final (standing, reason) in const [
      (
        BridgeRoutineStanding.accessEnded,
        'This thread’s access to your Workspace has ended.',
      ),
      (
        BridgeRoutineStanding.earlierThread,
        'This request names an earlier thread. scribe has continued in a new '
            'one.',
      ),
      (
        BridgeRoutineStanding.timePassed,
        'Its only time has passed, so it would never run.',
      ),
      (
        BridgeRoutineStanding.noAgent,
        'This thread no longer belongs to an agent on Mac Mini.',
      ),
      (BridgeRoutineStanding.otherHost, 'but scribe runs on Mac Mini.'),
    ]) {
      chat.host.routineStandingNow = standing;
      await chat.later();
      expectOne(find.textContaining(_named(reason)));
      expectOne(find.text('Cannot be added'));
      expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
    }
    chat
      ..host.routineOutcomes['decline'] = .declined
      ..closed();
    await tap(tester, find.text('Decline'));
    expectOne(mentioning(['Declined', 'Weekdays', '07:30', 'Morning news']));
    expect((chat.called('decline'), chat.called('add')), (1, 0));
  });

  testWidgets('without its host, a request that was never sent is declined on '
      'this device and asks no other host', (tester) async {
    final chat = await _chat(tester);
    final studio = FakeAgentHost()..environment = _studio;
    await chat.state.addHost(_studio, studio);
    await _cutOff(tester, chat);
    expectNone(find.byType(AgentAskCard));
    await _scheduledTasks(tester, chat.state);
    expectOne(_says('Liquid is not connected to Mac Mini. Nothing was sent.'));
    expectOne(find.text('Cannot be added now'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
    await tap(tester, find.text('Decline'));
    expectOne(mentioning(['Declined', 'Weekdays', '07:30', 'Morning news']));
    expect(chat.core.now((bridge) => bridge.routineRequests()), isEmpty);
    expect(studio.calls.where((call) => call.contains('routine')), isEmpty);
  });

  testWidgets('a tried Add whose host is gone claims nothing it knew before, '
      'and its Decline stays open', (tester) async {
    final chat = await _chat(tester, tried: true, found: .changed);
    await _cutOff(tester, chat);
    await _scheduledTasks(tester, chat.state);
    expectOne(_says(_unconfirmed));
    const idle =
        'Liquid is not connected to Mac Mini, so it is not checking now.';
    expectOne(_says('$idle $_only'));
    expect(_on(tester, 'Check again'), false);
    chat
      ..core.answers['decline_requested_routine'] =
          BridgeRoutineOutcome.unconfirmed
      ..recorded(declined: true);
    await tap(tester, find.text('Decline…'));
    await tap(tester, find.text('Decline'));
    expectOne(find.text('Declined, not confirmed'));
    expectOne(_says('$idle This request stays open.'));
  });

  testWidgets('an unconfirmed Add is only checked again, and Decline asks '
      'first, deletes nothing and stays open until the routine is gone', (
    tester,
  ) async {
    final chat = await _chat(tester);
    chat
      ..host.failures['add routine'] = 'The connection ended.'
      ..host.routineOutcomes['check'] = .unconfirmed
      ..recorded();
    await tap(tester, find.text('Add'));
    _claims(chat, null);
    expectOne(_says(_unconfirmed));
    expectOne(
      _says('Liquid checks while it is open and connected to Mac Mini. $_only'),
    );
    expectOne(find.text('Not confirmed'));
    await tap(tester, find.text('Check again'));
    await chat.later();
    expect(chat.called('add'), 1);

    await tap(tester, find.text('Decline…'));
    expectOne(find.text('Decline “Morning news”?'));
    expectOne(
      _says(
        'Liquid cannot delete the routine safely, so it deletes nothing. If '
        'the routine exists on Mac Mini, it may keep running as scheduled '
        'until you delete it in T3 Code there. The request stays open until '
        'its outcome is clear.',
      ),
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(chat.called('decline'), 0);

    chat
      ..host.routineOutcomes['decline'] = .unconfirmed
      ..recorded(declined: true);
    await tabTo(tester, _button('Decline…'));
    for (var i = 0; i < 2; i++) {
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
    }
    expectOne(find.text('Declined, not confirmed'));
    expectNone(find.byType(PrimaryButton));

    chat.host.routineOutcomes['check'] = .stillThere;
    await chat.later();
    expectOne(find.text('Declined, still there'));
    expectOne(
      _says(
        'To remove it, delete “Morning news” in T3 Code on Mac Mini. This '
        'request stays open until Liquid can tell that the routine is gone.',
      ),
    );
    expectNone(find.byType(PrimaryButton));

    chat
      ..host.routineOutcomes['check'] = .declined
      ..closed();
    await chat.later();
    expectOne(
      _says(
        'Declined · Weekdays at 07:30 · not on Mac Mini · Routine “Morning news”',
      ),
    );
    expect((chat.called('decline'), chat.called('add')), (1, 1));
  });

  const oneTime =
      'Liquid cannot tell which. T3 Code deletes a one-time routine once it '
      'has run successfully.';
  for (final (found, once, status, fact, detail, decline) in const [
    (
      BridgeRoutineOutcome.changed,
      false,
      'Changed',
      'The routine exists on Mac Mini, but has changed since this request. '
          'Liquid does not delete it.',
      'Keep as is closes this request and leaves the routine as it is now. To '
          'remove it instead, delete “Morning news” in T3 Code on Mac Mini.',
      null,
    ),
    (
      BridgeRoutineOutcome.unproven,
      false,
      'Origin uncertain',
      'A routine with this ID exists on Mac Mini and may run as scheduled. '
          'Liquid cannot confirm that this request created it or that it is '
          'unchanged.',
      'Keep as is closes this request. Neither choice deletes the routine.',
      'Decline…',
    ),
    (
      BridgeRoutineOutcome.moved,
      false,
      'Moved',
      'The routine moved to another host with the agent.',
      'Keep as is closes this request and leaves the routine unchanged on the '
          'new host.',
      null,
    ),
    (
      BridgeRoutineOutcome.untraced,
      true,
      'Not found',
      'Mac Mini did not confirm the routine, and it is not there now.',
      'It may never have been created, may have run already or may have been '
          'removed. $oneTime',
      'Decline',
    ),
    (
      BridgeRoutineOutcome.untraced,
      false,
      'Not found',
      'Mac Mini did not confirm the routine, and it is not there now.',
      'It may never have been created or may have been removed. Liquid cannot '
          'tell whether it ran.',
      'Decline',
    ),
    (
      BridgeRoutineOutcome.removed,
      true,
      'No longer there',
      'Mac Mini confirmed the routine, but it is no longer there.',
      'It may have run already or may have been removed. $oneTime',
      'Decline',
    ),
    (
      BridgeRoutineOutcome.removed,
      false,
      'No longer there',
      'Mac Mini confirmed the routine, but it is no longer there.',
      'Liquid cannot tell whether it ran before it disappeared.',
      'Decline',
    ),
  ]) {
    testWidgets('a ${once ? 'one-time' : 'recurring'} routine found '
        '${found.name} is never added again and can be kept as it is', (
      tester,
    ) async {
      final chat = await _chat(
        tester,
        once: once ? '2100-12-28T09:00:00Z' : null,
        tried: true,
        found: found,
      );
      for (final text in [status, fact, detail]) {
        expectOne(_says(text));
      }
      final close = once ? 'Close request' : 'Keep as is';
      expect(
        [
          for (final label in _answers)
            if (_button(label).evaluate().isNotEmpty) label,
        ],
        [?decline, close],
      );
      if (decline == 'Decline') {
        expectOne(find.textContaining('$close only closes this request. '));
      }
      chat
        ..host.routineOutcomes.addAll({'leave': .left, 'decline': .declined})
        ..closed();
      final declines = decline == 'Decline' && !once;
      await tap(tester, find.text(declines ? 'Decline' : close));
      expectNone(find.byType(ActionDialog));
      expectOne(
        find.text(
          declines
              ? 'Declined · Weekdays at 07:30 · Routine “Morning news”'
              : '${once ? 'Request closed' : 'Kept as is'} · Routine “Morning news”',
        ),
      );
      expect(chat.called('add'), 0);
    });
  }

  testWidgets('an Add that was never sent waits like a new request only while '
      'its host calls it ready', (tester) async {
    final chat = await _chat(tester, tried: true, found: .notThere);
    expectOne(_button('Add'));
    expect(_on(tester, 'Add'), true);
    chat.host.routineStandingNow = .unresolved;
    await chat.later();
    expectOne(_says(_unconfirmed));
    expectNone(_button('Add'));
  });

  testWidgets('a request answered elsewhere follows what the core recorded', (
    tester,
  ) async {
    final chat = await _chat(tester);
    chat
      ..host.routineOutcomes.addAll({'add': .stillThere, 'check': .stillThere})
      ..recorded(declined: true);
    await tap(tester, find.text('Add'));
    expectOne(find.text('Declined, still there'));
    expectNone(find.byType(PrimaryButton));
    _claims(chat, null);

    chat.closed();
    await chat.workspace.agentWork.readRoutines();
    await tester.pumpAndSettle();
    expectNone(find.byType(AgentAskCard));
  });

  testWidgets('a request expires when its agent goes on in a new thread', (
    tester,
  ) async {
    final chat = await _chat(tester);
    chat
      ..host.expiredRoutines = [chat.request.id]
      ..closed();
    chat.host.announceAgentChange();
    await tester.pumpAndSettle();
    expectNone(find.byType(AgentAskCard));
    expectOne(mentioning(['Expired', 'Weekdays', '07:30', 'Morning news']));
  });

  for (final (label, call, tried, known, unknown) in const [
    (
      'Add',
      'add',
      false,
      'Could not add the routine. Nothing was sent.',
      'Could not confirm whether the routine was added.',
    ),
    (
      'Decline',
      'decline',
      false,
      'Could not decline the routine. The request is still open.',
      'Could not confirm whether the request was declined.',
    ),
    (
      'Keep as is',
      'leave',
      true,
      'Could not close the request. It is still open.',
      'Could not confirm whether the request was closed.',
    ),
  ]) {
    testWidgets('a failed $label says only what is known after the request '
        'was read again', (tester) async {
      for (final read in const [true, false]) {
        final chat = await _chat(
          tester,
          tried: tried,
          found: tried ? .changed : null,
        );
        chat.host.failures['$call routine'] = 'secret detail';
        if (!read) chat.core.failures['routine_requests'] = 'locked';
        await tap(tester, find.text(label));
        _claims(chat, read ? known : unknown);
        expect(_on(tester, label), true);
        expect(chat.called(call), 1);
        await tester.pumpWidget(const SizedBox());
      }
    });
  }

  testWidgets('a host that does not answer gets no second check and holds back '
      'no other host, nor its own next connection', (tester) async {
    final chat = await _chat(tester, tried: true, found: .unconfirmed);
    final studio = FakeAgentHost()
      ..environment = _studio
      ..routineOutcomes['check'] = .unconfirmed;
    await chat.state.addHost(_studio, studio);
    chat.core.answers['routine_requests'] = [
      _tried(chat.request),
      _tried(chat.request, id: 'other', host: _studio),
    ];
    await chat.workspace.agentWork.readRoutines();
    final stalled = chat.host.gates['check routine'] = Completer<void>();
    await chat.later();
    final (asked, before) = (chat.called('check'), studio.calls.length);
    await chat.later();
    await chat.later();
    expect(chat.called('check'), asked);
    expect(studio.calls.length, greaterThan(before));

    await _cutOff(tester, chat);
    final next = _host()..routineOutcomes['check'] = .moved;
    await chat.state.addHost(null, next);
    await tester.pumpAndSettle();
    expectOne(find.text('Moved'));
    chat.host.routineOutcomes['check'] = .changed;
    stalled.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Changed'));
  });

  testWidgets('a reconnect during an Add sends no second one', (tester) async {
    final chat = await _chat(tester);
    final stalled = chat.host.gates['add routine'] = Completer<void>();
    chat.host.routineOutcomes['add'] = .unconfirmed;
    await press(tester, find.text('Add'));
    await _cutOff(tester, chat);
    final next = _host();
    await chat.state.addHost(null, next);
    await chat.later();
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (false, false));
    stalled.complete();
    await tester.pumpAndSettle();
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, true));
    expect(next.calls.where((call) => call == 'add routine'), isEmpty);
  });

  testWidgets(
    'a check that began before Decline does not replace its outcome',
    (tester) async {
      final chat = await _chat(tester, tried: true, found: .unconfirmed);
      final slow = chat.host.gates['check routine'] = Completer<void>();
      await tester.pump(routineCheck);
      chat.host.routineOutcomes.addAll({
        'decline': .changed,
        'check': .changed,
      });
      await tap(tester, find.text('Decline…'));
      await tap(tester, find.text('Decline'));
      final next = chat.host.gates['check routine'] = Completer<void>();
      slow.complete();
      await tester.pumpAndSettle();
      expectOne(find.text('Changed'));
      next.complete();
      await tester.pumpAndSettle();
    },
  );

  testWidgets('a request that arrives shows only in its thread, and another '
      'thread’s is announced', (tester) async {
    final chat = await _chat(tester, asks: false);
    chat.core
      ..allowAgent(
        thread: 'thread-other',
        host: fakeEnvironment,
        profile: 'agent-scribe',
      )
      ..asks(thread: 'thread-other', title: 'Other news');
    await tester.pumpAndSettle();
    expectNone(find.byType(AgentAskCard));
    expect(
      chat.state.notices.value.single.text,
      endsWith(' wants to add a routine'),
    );
    chat.core.asks();
    await tester.pumpAndSettle();
    expectOne(find.text(_title));
  });

  testWidgets('a tried request of a thread that is not listed is settled under '
      'Scheduled tasks', (tester) async {
    final chat = await _chat(tester, tried: true, found: .unproven);
    chat.host
      ..agentList = []
      ..routineStandingNow = .noAgent
      ..threadList = [];
    await chat.state.loadThreads();
    await chat.later();
    expectNone(find.byType(AgentAskCard));
    await _scheduledTasks(tester, chat.state);
    chat
      ..host.routineOutcomes['leave'] = .left
      ..closed();
    await tap(tester, find.text('Keep as is'));
    expect((chat.called('add'), chat.called('leave')), (0, 1));
    expectNone(find.byType(AgentAskCard));
    expectOne(find.byType(AskLine));
  });

  testWidgets('the notice of a request without a listed thread opens Scheduled '
      'tasks, where it is declined', (tester) async {
    final chat = await _chat(tester, asks: false, standing: .noAgent);
    chat.host.threadList = [];
    await chat.state.loadThreads();
    chat.core.asks();
    await tester.pumpAndSettle();
    expectNone(find.byType(AgentAskCard));
    chat.state.notices.value.single.open!();
    await tester.pumpAndSettle();
    expectOne(find.text('Cannot be added'));
    chat
      ..host.routineOutcomes['decline'] = .declined
      ..closed();
    await tap(tester, find.text('Decline'));
    expectNone(find.byType(AgentAskCard));
    expectOne(find.byType(AskLine));
  });

  testWidgets('a name of hidden characters leaves the warning and every answer '
      'in reach on a phone', (tester) async {
    final chat = await _chat(
      tester,
      text: 'https://example.com/${'long' * 80}',
      title: '${'\u200B' * 199}a',
    );
    await tester.pumpWidget(const SizedBox());
    await tester.binding.setSurfaceSize(const Size(320, 640));
    final cards = AgentCards(
      state: chat.state,
      workspace: chat.workspace,
      showsThread: () => true,
      openScheduledTasks: () {},
    );
    final request = chat.request;
    for (final (shown, warning, answers) in [
      (request, 'Liquid cannot verify', ['Decline', 'Add']),
      (_tried(request), 'Declining deletes', ['Decline…', 'Check again']),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.dark),
          home: Scaffold(
            body: SingleChildScrollView(child: RoutineAsk(cards, shown)),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(_button(answers.last));
      await tester.pumpAndSettle();
      await tester.pump(answerStands);
      expect(find.textContaining(warning).hitTestable(), findsOne);
      for (final answer in answers) {
        expect(_button(answer).hitTestable(), findsOne);
      }
    }
    await tap(tester, find.text('Decline…'));
    expectOne(find.text('Decline this routine?'));
    for (final answer in ['Cancel', 'Decline']) {
      expect(_button(answer).hitTestable(), findsOne);
    }
    await tester.ensureVisible(
      find.textContaining('Liquid cannot delete the routine safely'),
    );
    expect(
      find
          .textContaining('Liquid cannot delete the routine safely')
          .hitTestable(),
      findsOne,
    );
    cards.dispose();
  });

  testWidgets('a focused Check again never becomes another answer', (
    tester,
  ) async {
    for (final (found, answer) in const [
      (BridgeRoutineOutcome.notThere, 'Add'),
      (BridgeRoutineOutcome.changed, 'Keep as is'),
    ]) {
      final chat = await _chat(tester, tried: true, found: .unconfirmed);
      await tabTo(tester, _button('Check again'));
      final checked = chat.called('check');
      chat.host.routineOutcomes['check'] = found;
      await chat.later();
      expectOne(_button(answer));
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect((chat.called('add'), chat.called('leave')), (0, 0));
      expect(chat.called('check'), greaterThan(checked));
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a Decline confirmed after the outcome changed answers nothing', (
    tester,
  ) async {
    final chat = await _chat(tester, tried: true, found: .unconfirmed);
    await tap(tester, find.text('Decline…'));
    chat.host.routineOutcomes['check'] = .changed;
    await chat.later();
    await tap(tester, find.text('Decline'));
    expect(chat.called('decline'), 0);
    expectOne(find.text('Changed'));
  });

  testWidgets('Add waits for a ready standing and a known agent with Full '
      'Access, and again after a reconnect', (tester) async {
    final chat = await _chat(tester);
    expect(_on(tester, 'Add'), true);

    chat.host.failures['routine standing'] = 'no answer';
    await chat.later();
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
    await chat.later();
    expect(_on(tester, 'Add'), true);

    await _cutOff(tester, chat);
    final next = _host()..agentList = [];
    final gate = next.gates['routine standing'] = Completer<void>();
    await chat.state.addHost(null, next);
    await tester.pumpAndSettle();
    expectOne(_button('Add'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
    gate.complete();
    await tester.pumpAndSettle();
    expect(_on(tester, 'Add'), false);

    next.agentList = [agentOf('scribe', thread: _thread)];
    await chat.later();
    expect(_on(tester, 'Add'), true);

    await _cutOff(tester, chat);
    final last = _host()
      ..failures['agents'] = 'no answer'
      ..routineStandingNow = .restricted;
    await chat.state.addHost(null, last);
    await tester.pumpAndSettle();
    expectOne(_says('scribe does not have Full Access on Mac Mini.'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));

    last.routineStandingNow = .ready;
    await chat.later();
    expect(_on(tester, 'Add'), true);
    final slow = last.gates['routine standing'] = Completer<void>();
    last
      ..agentList = [
        agentOf('scribe', thread: _thread, permissions: .supervised),
      ]
      ..announceAgentChange();
    await tester.pumpAndSettle();
    expectOne(_says('scribe does not have Full Access on Mac Mini.'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
    slow.complete();
    await tester.pumpAndSettle();
    expect(_on(tester, 'Add'), false);
  });

  testWidgets('a time Liquid cannot read is shown as asked and not added', (
    tester,
  ) async {
    await _chat(tester, once: '2100-12-28T09:00:00+01:00[Europe/Berlin]');
    expectOne(find.text('Once, 2100-12-28T09:00:00+01:00[Europe/Berlin]'));
    expect((_on(tester, 'Decline'), _on(tester, 'Add')), (true, false));
  });
}
