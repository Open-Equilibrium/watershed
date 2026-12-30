import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/handoff_notice.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'card_automations_test.dart' show daily, scheduleOf;
import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

const _box = 'ws://studio:3774';
const _notManaged = 'Not managed by Liquid here.';
const _nothing = 'Nothing was confirmed yet';
const _unproven = 'Could not confirm whether Liquid manages these routines';
const _access = 'news-bot does not have Full Access on Mac Mini';

BridgeAutomation _routine(
  String id,
  String title, {
  bool enabled = true,
  BridgeDelivery? delivery = .queue,
  BridgeSchedule? schedule,
}) => BridgeAutomation(
  id: id,
  createdAt: '$id was made',
  title: title,
  schedule: schedule ?? daily('07:30', weekdays: const [1, 2, 3, 4, 5]),
  enabled: enabled,
  lastRun: .never,
  delivery: delivery,
);

BridgeArrivedRoutine _arrived(
  String id,
  String title, {
  bool enabled = false,
  BridgeDelivery? delivery = .queue,
  bool came = true,
  bool starts = true,
  bool proposed = false,
  String version = 'v1',
  String prompt = 'Read the feeds.',
  BridgePermissions permissions = .fullAccess,
  BridgeSchedule? schedule,
  BridgeModelChoice? model = const BridgeModelChoice(
    instance: 'codex',
    model: 'gpt-6.1',
    optionIds: [],
    values: [],
  ),
}) => BridgeArrivedRoutine(
  routine: _routine(
    id,
    title,
    enabled: enabled,
    delivery: delivery,
    schedule: schedule,
  ),
  prompt: prompt,
  model: model,
  permissions: permissions,
  came: came,
  starts: starts,
  proposed: proposed,
  version: version,
);

BridgeHandoff _handoff(BridgeHandoffState state) => BridgeHandoff(
  handoffId: 'handoff-1',
  state: state,
  environmentId: 'env-studio',
  label: 'Studio',
);

final _news = _arrived('r1', 'Morning news');
final _links = _arrived('r2', 'Check links', starts: false);

typedef _Card = ({SessionState state, FakeAgentHost host, FakeSession session});

void main() {
  Future<_Card> show(
    WidgetTester tester, {
    List<BridgeArrivedRoutine>? arrived,
    BridgePermissions permissions = .fullAccess,
    List<BridgeAutomation> tasks = const [],
    String thread = 'thread-1',
    FakeAgentHost? computer,
    BridgeElsewhere? elsewhere,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 1400));
    final session = FakeSession()..automationList = tasks;
    late FakeAgentHost host;
    final state = await pumpCard(
      tester,
      session: session,
      agents: [
        agentOf(
          'news-bot',
          thread: thread,
          threads: {thread, 'thread-1'}.toList(),
          permissions: permissions,
          elsewhere: elsewhere,
        ),
      ],
      address: _box,
      computer: computer,
      height: 1200,
      prepare: (made) {
        host = made
          ..hostName = 'Mac Mini'
          ..arrivedList = arrived ?? [_news, _links];
      },
    );
    return (state: state, host: host, session: session);
  }

  final review = find.byKey(const Key('review-arrived'));
  Finder pick(String id) => find.byKey(Key('arrived-$id'));
  Finder keep([int count = 0]) => find.widgetWithText(
    SecondaryButton,
    count == 0 ? 'Keep paused' : 'Keep $count paused',
  );
  Finder manage(int count) => find.widgetWithText(
    PrimaryButton,
    'Manage $count routine${count == 1 ? '' : 's'}',
  );
  Finder start(int count) => find.widgetWithText(
    PrimaryButton,
    'Start $count routine${count == 1 ? '' : 's'} here',
  );
  bool canPress(WidgetTester tester, Finder finder) =>
      switch (tester.widget(finder)) {
        PrimaryButton(:final onPressed) ||
        SecondaryButton(:final onPressed) => onPressed != null,
        _ => false,
      };
  bool? picked(WidgetTester tester, String id) =>
      tester.widget<Checkbox>(pick(id)).value;
  Iterable<String> sent(FakeAgentHost host) =>
      host.calls.where((call) => call.startsWith(RegExp('manage|start ')));

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> open(WidgetTester tester, [List<String> ids = const []]) async {
    await tap(tester, review);
    for (final id in ids) {
      await tap(tester, pick(id));
    }
  }

  testWidgets('routines that came with a move are offered, and only as long as '
      'there are some', (tester) async {
    final card = await show(tester);
    expectOne(find.text('2 routines came with the move'));
    expectOne(find.text('1 is paused until you start it here.'));
    expect(
      tester.getSemantics(review),
      isSemantics(label: 'Review…', isButton: true, hasTapAction: true),
    );

    card.host.arrivedList = [_links];
    card.host.announceAgentChange();
    await tester.pumpAndSettle();
    expectOne(find.text('1 routine came with the move'));
    expectOne(find.text(_notManaged));

    card.host.arrivedList = [];
    card.host.announceAgentChange();
    await tester.pumpAndSettle();
    expectNone(review);
    expectNone(find.text(_notManaged));
  });

  testWidgets('one click starts every routine that ran before the move, and '
      'a switch starts one', (tester) async {
    final card = await show(
      tester,
      arrived: [
        _news,
        _links,
        _arrived('r3', 'Weekly report'),
        _arrived('r4', 'Digest', proposed: true),
      ],
    );
    expectOne(find.text('4 routines came with the move'));
    expectOne(find.text('2 are paused until you start them here.'));
    expect(find.byType(Switch), findsNWidgets(3));
    final gate = card.host.gates['agentStartRoutines'] = Completer();
    await tester.tap(start(2));
    await tester.pump();
    expect(
      canPress(
        tester,
        find.widgetWithText(PrimaryButton, 'Starting 2 routines…'),
      ),
      isFalse,
    );
    expectNone(find.byType(Switch));
    card.host.arrivedList = [_links];
    gate.complete();
    await tester.pumpAndSettle();
    expect(sent(card.host), [
      'start agent-news-bot r1|r1 was made|v1, r3|r3 was made|v1',
    ]);
    expectNone(find.byType(PrimaryButton));

    await tap(tester, find.byType(Switch));
    expect(sent(card.host).last, 'start agent-news-bot r2|r2 was made|v1');
  });

  testWidgets('one click also starts the routines behind Show all', (
    tester,
  ) async {
    final card = await show(
      tester,
      arrived: [for (var n = 1; n < 9; n++) _arrived('r$n', 'Routine $n')],
    );
    expectNone(find.text('Routine 8'));
    await tap(tester, find.text('Show all 8'));
    expectOne(find.text('Routine 8'));
    expectNone(find.text('Show all 8'));
    await tap(tester, start(8));
    expect(sent(card.host).single, contains('r8|r8 was made|v1'));
  });

  testWidgets('a routine that could not be started stays paused and is named', (
    tester,
  ) async {
    final card = await show(
      tester,
      arrived: [_news, _arrived('r3', 'Weekly report')],
    );
    card.host.failures['agentStartRoutines'] = 'This routine changed.';
    card.host.onManaged = () => card.host.arrivedList = [
      _news,
      _arrived('r3', 'Weekly report', version: 'v2'),
    ];
    await tap(tester, start(2));
    expectOne(find.text('Nothing was started'));
    expectOne(
      find.text(
        '“Morning news” is still paused. “Weekly report” changed on Mac Mini. '
        'Check with Review…, then start again.',
      ),
    );

    card.host.failures['agentStartRoutines'] = 'T3 Code did not answer.';
    card.host.onManaged = () {
      card.host.arrivedList = [_arrived('r3', 'Weekly report', version: 'v2')];
      card.state.thread.automations.value = [_routine('r1', 'Morning news')];
    };
    await tap(tester, start(2));
    expectOne(find.text('1 of 2 routines started'));
    expectOne(
      find.text(
        '“Morning news” is on. “Weekly report” is still paused. T3 Code did '
        'not answer.',
      ),
    );
    expectOne(start(1));
  });

  testWidgets('after a lost answer the card says what runs, and never that '
      'nothing was started', (tester) async {
    final card = await show(
      tester,
      arrived: [_news, _arrived('r3', 'Weekly report')],
    );
    card.host.failures['agentStartRoutines'] = 'T3 Code did not answer.';
    card.host.onManaged = () => card.host.arrivedList = [
      _arrived('r1', 'Morning news', enabled: true, version: 'v2'),
    ];
    await tap(tester, start(2));
    expectOne(find.text('1 of 2 routines started'));
    expectOne(
      find.text(
        '“Morning news” is on. “Weekly report” is no longer here. T3 Code did '
        'not answer.',
      ),
    );
    expectNone(find.text('Nothing was started'));

    card.state.thread.automations.value = [_routine('r3', 'Weekly report')];
    await tester.pumpAndSettle();
    expectNone(find.textContaining('T3 Code did not answer.'));

    card.host
      ..failures['agentStartRoutines'] = 'The connection closed.'
      ..arrivedList = [_news];
    card.host.announceAgentChange();
    await tester.pumpAndSettle();
    card.host.onManaged = () =>
        card.host.failures['agentArrivedRoutines'] = 'closed';
    await tap(tester, start(1));
    expectOne(find.text('Could not confirm whether these routines started.'));
    expectOne(find.text('The connection closed.'));
  });

  for (final (name, handoff, permissions, text) in [
    (
      'while the agent moves',
      _handoff(.pending),
      BridgePermissions.fullAccess,
      'news-bot is moving to Studio. You start them there.',
    ),
    (
      'once the thread is elsewhere',
      _handoff(.departed),
      BridgePermissions.fullAccess,
      'The thread is on Studio now, so they cannot run here. Try again in the '
          'chat brings news-bot and its routines there.',
    ),
    (
      'without Full Access',
      null,
      BridgePermissions.auto,
      'They are paused. Liquid cannot start them, because news-bot does not '
          'have Full Access here. Turn them on in T3 Code.',
    ),
  ]) {
    testWidgets('$name nothing can be started here', (tester) async {
      final card = await show(tester, permissions: permissions);
      card.state.thread.handoff.value = handoff;
      await tester.pumpAndSettle();
      expectOne(find.text(text));
      expectNone(find.byType(PrimaryButton));
      expectNone(find.byType(Switch));
    });
  }

  testWidgets('after a move that failed, the paused routines start here', (
    tester,
  ) async {
    final card = await show(
      tester,
      arrived: [_arrived('r1', 'Morning news', came: false)],
    );
    card.state.thread.handoff.value = _handoff(.failed);
    await tester.pumpAndSettle();
    expectOne(find.text('1 routine is paused'));
    expectOne(
      find.text(
        'news-bot did not move. It stays paused until you start it here.',
      ),
    );
    await tap(tester, start(1));
    expect(sent(card.host), ['start agent-news-bot r1|r1 was made|v1']);
  });

  testWidgets('a routine that is on is never called paused', (tester) async {
    await show(
      tester,
      permissions: .auto,
      arrived: [
        _news,
        _arrived('r2', 'Check links', enabled: true, starts: false),
      ],
    );
    expectOne(
      find.text(
        '1 of 2 are paused. Liquid cannot start them, because news-bot does '
        'not have Full Access here. Turn them on in T3 Code.',
      ),
    );
  });

  testWidgets('a paused one-time routine whose time has passed says so', (
    tester,
  ) async {
    await show(
      tester,
      arrived: [
        _arrived(
          'r1',
          'Remind me',
          schedule: scheduleOf(.once, runAt: '2026-01-01T07:00:00.000Z'),
        ),
      ],
    );
    expectOne(
      find.text(
        'The time of “Remind me” has passed, so nothing is left to start.',
      ),
    );
    expectNone(find.text(_notManaged));
    expectNone(find.byType(Switch));
  });

  testWidgets('a move that waits says that its routines stay paused, and the '
      'card is read again once it ends', (tester) async {
    final card = await show(tester);
    final thread = card.state.thread..handoff.value = _handoff(.pending);
    await pumpApp(
      tester,
      Material(
        child: ValueListenableBuilder(
          valueListenable: thread.handoff,
          builder: (_, handoff, _) => HandoffNotice(
            state: card.state,
            handoff: handoff!,
            onRetry: () {},
          ),
        ),
      ),
    );
    const keeps = 'Sending a message keeps it here instead.';
    expectOne(
      find.text('$keeps Its routines stay paused until you start them.'),
    );
    thread.arrived.value = const [];
    await tester.pumpAndSettle();
    expectOne(find.text(keeps));
  });

  for (final (standing, notices) in [
    (
      BridgeElsewhereStanding.silent,
      'only while the link to Studio is the same as during the move and '
          'news-bot has not moved on from here.',
    ),
    (
      BridgeElsewhereStanding.unlinked,
      'Liquid does not notice news-bot there, also not after you link Studio '
          'again.',
    ),
  ]) {
    testWidgets('a person can say that a host that is ${standing.name} is '
        'gone, after reading what that means', (tester) async {
      final card = await show(
        tester,
        arrived: [],
        elsewhere: BridgeElsewhere(
          host: 'Studio',
          job: 'job-1',
          standing: standing,
        ),
      );
      expectOne(find.text('Did news-bot arrive on Studio?'));
      expectNone(review);
      final gone = find.widgetWithText(SecondaryButton, 'Studio is gone…');
      Iterable<String> said() =>
          card.host.calls.where((call) => call.startsWith('go on'));
      await tap(tester, gone);
      expectOne(find.textContaining('started here and on Studio run twice.'));
      expectOne(find.textContaining(notices));
      expectOne(find.textContaining('It starts nothing'));
      await tap(tester, find.text('Cancel'));
      expect(said(), isEmpty);

      await tap(tester, gone);
      card.host.agentList = [
        agentOf('news-bot', thread: 'thread-1', elsewhere: null),
      ];
      await tap(tester, find.widgetWithText(DangerButton, 'Studio is gone'));
      expect(said(), ['go on without agent-news-bot job-1']);
      expectNone(find.text('Did news-bot arrive on Studio?'));
    });
  }

  for (final (standing, title, text) in [
    (
      BridgeElsewhereStanding.unclear,
      'Did news-bot arrive on Studio?',
      'Wait a little.',
    ),
    (
      BridgeElsewhereStanding.forgotten,
      'Did news-bot arrive on Studio?',
      'Studio can no longer say.',
    ),
    (
      BridgeElsewhereStanding.arrived,
      'news-bot arrived on Studio',
      'They cannot start here any more',
    ),
  ]) {
    testWidgets('a host that is ${standing.name} is never called gone, and '
        'nothing starts here', (tester) async {
      await show(
        tester,
        elsewhere: BridgeElsewhere(
          host: 'Studio',
          job: 'job-1',
          standing: standing,
        ),
      );
      expectOne(find.text(title));
      expectOne(find.textContaining(text));
      expectOne(find.text('Morning news'));
      expectNone(find.textContaining('is gone'));
      expectNone(find.byType(Switch));
      expectNone(find.byType(PrimaryButton));
    });
  }

  testWidgets('the review shows every routine with nothing selected, and '
      'keeps exactly the selected ones paused', (tester) async {
    final card = await show(
      tester,
      arrived: [
        _arrived('r1', 'Morning news', enabled: true, starts: false),
        _arrived(
          'r2',
          'Check links',
          permissions: .supervised,
          delivery: .steerOrStart,
        ),
        _arrived('r3', 'Weekly report', proposed: true, version: 'v3'),
      ],
    );
    await open(tester);
    expectOne(find.text('Routines of “news-bot” on Mac Mini'));
    expectNone(find.text(_access));
    Finder shown(String text) => find.descendant(
      of: find.byType(ActionDialog),
      matching: find.text(text),
    );
    for (final text in [
      'Weekdays at 07:30 · on',
      'Weekdays at 07:30 · paused',
      'Weekdays at 07:30 · not on Mac Mini yet',
      'Supervised. Liquid can run only routines with Full Access.',
      'Its review is still open in the chat. Once you keep it here, Apply '
          'creates it.',
      'gpt-6.1 · steers the current turn when it can',
      'This starts nothing and pauses nothing. Routines you leave out stay on '
          'the card. No permission changes.',
    ]) {
      expectOne(shown(text));
    }
    expect(find.text('Read the feeds.'), findsNWidgets(3));
    expect(find.text('gpt-6.1 · waits for the current turn'), findsNWidgets(2));
    expect(
      find.text(
        'Full Access, unattended. Each run can change files and run commands '
        'without asking you.',
      ),
      findsNWidgets(2),
    );
    for (final id in ['r1', 'r2', 'r3']) {
      expect(picked(tester, id), isFalse);
    }
    expect(canPress(tester, keep()), isFalse);
    expectNone(
      find.descendant(
        of: find.byType(ActionDialog),
        matching: find.textContaining(RegExp('^Start ')),
      ),
    );

    await tap(tester, pick('r2'));
    expectOne(keep(1));
    await tap(tester, pick('r1'));
    expectOne(manage(2));
    await tap(tester, pick('r2'));
    await tap(tester, pick('r3'));
    card.host.onManaged = () => card.host.arrivedList = [_links];
    await tap(tester, manage(2));
    expect(sent(card.host), [
      'manage agent-news-bot r1|r1 was made|v1, r3|r3 was made|v3',
    ]);
    expectNone(find.byType(ActionDialog));
    expectOne(find.text('1 routine came with the move'));
  });

  testWidgets('closing the review manages nothing', (tester) async {
    final card = await show(tester);
    await open(tester, ['r1']);
    await tap(tester, find.text('Close'));
    expect(sent(card.host), isEmpty);
    expectOne(find.text('2 routines came with the move'));
  });

  testWidgets('hidden characters of a routine are spelled out', (tester) async {
    await show(
      tester,
      arrived: [
        _arrived(
          'r1',
          'News\u202E',
          prompt: 'Read\u200B this.\nThen <U+200B>.',
        ),
      ],
    );
    await open(tester);
    expect(find.text('News<U+202E>'), findsNWidgets(2));
    expectOne(find.text('Read<U+200B> this.\nThen <U+003C>U+200B>.'));
  });

  testWidgets('without Full Access the review says what Liquid can do and '
      'still manages', (tester) async {
    final card = await show(
      tester,
      permissions: .auto,
      arrived: [
        _arrived('r1', 'Morning news', permissions: .auto),
        _arrived(
          'r3',
          'Weekly report',
          permissions: .autoAcceptEdits,
          proposed: true,
        ),
      ],
    );
    await open(tester);
    for (final text in [
      _access,
      'You can still let Liquid manage these routines. Liquid can then show, '
          'pause and delete them. It cannot start, edit, turn on or apply '
          'them.',
      'Permission mode: Auto. Liquid cannot start it.',
      'Permission mode: Auto-accept edits. Liquid cannot start it.',
      'Its review is still open in the chat. It cannot be applied without '
          'Full Access.',
    ]) {
      expectOne(find.text(text));
    }
    expect(picked(tester, 'r1'), isFalse);
    await tap(tester, pick('r1'));
    await tap(tester, keep(1));
    expect(sent(card.host), ['manage agent-news-bot r1|r1 was made|v1']);
  });

  testWidgets('a routine that changed is deselected and shown as it is now, '
      'and nothing is sent again by itself', (tester) async {
    final card = await show(tester);
    await open(tester, ['r1', 'r2']);
    card.host
      ..failures['agentConfirmRoutines'] = 'This routine changed.'
      ..arrivedList = [_news, _arrived('r2', 'Check links', version: 'v2')];
    await tap(tester, keep(2));
    expectOne(find.text(_nothing));
    expectOne(
      find.text('“Check links” changed. The current details are below.'),
    );
    expectOne(
      find.text('Changed while this was open. Check it and select it again.'),
    );
    expect(find.text('Weekdays at 07:30 · paused'), findsNWidgets(2));
    expect(picked(tester, 'r1'), isTrue);
    expect(picked(tester, 'r2'), isFalse);
    expect(sent(card.host), hasLength(1));

    await tap(tester, pick('r2'));
    expectNone(
      find.text('Changed while this was open. Check it and select it again.'),
    );
    await tap(tester, keep(2));
    expect(
      sent(card.host).last,
      'manage agent-news-bot r1|r1 was made|v1, r2|r2 was made|v2',
    );
  });

  testWidgets('a routine made anew under the same ID is not taken for the '
      'selected one', (tester) async {
    final card = await show(tester);
    await open(tester, ['r1', 'r2']);
    final again = _arrived('r2', 'Check links');
    card.host
      ..failures['agentConfirmRoutines'] = 'gone'
      ..arrivedList = [
        _news,
        BridgeArrivedRoutine(
          routine: BridgeAutomation(
            id: 'r2',
            createdAt: 'later',
            title: 'Check links',
            schedule: again.routine.schedule,
            enabled: true,
            lastRun: .never,
          ),
          prompt: again.prompt,
          permissions: again.permissions,
          came: true,
          starts: true,
          proposed: false,
          version: again.version,
        ),
      ];
    await tap(tester, keep(2));
    expectOne(find.text(_unproven));
    expectOne(find.text('“Check links” is no longer in this list.'));
    expect(picked(tester, 'r2'), isFalse);
  });

  for (final shown in [false, true]) {
    testWidgets('after a lost answer, routines another device manages '
        '${shown ? 'and shows ' : ''}meanwhile leave the outcome open', (
      tester,
    ) async {
      final card = await show(
        tester,
        arrived: [_news, _links, _arrived('r3', 'Weekly report')],
      );
      await open(tester, ['r1', 'r2', 'r3']);
      card.host
        ..failures['agentConfirmRoutines'] = 'The connection closed.'
        ..arrivedList = [_news, _arrived('r3', 'Weekly report', version: 'v2')];
      if (shown) {
        card.state.thread.automations.value = [_routine('r2', 'Check links')];
      }
      await tap(tester, keep(3));
      expectOne(find.text(_unproven));
      expectOne(
        find.text(
          '“Check links” is no longer in this list.\n'
          '“Weekly report” changed. The current details are below.',
        ),
      );
      for (final claim in [_nothing, 'managed by Liquid.', 'available']) {
        expectNone(find.textContaining(claim));
      }
      expect(picked(tester, 'r1'), isTrue);
      expect(picked(tester, 'r3'), isFalse);
      expect(sent(card.host), hasLength(1));

      card.state.thread.automations.value = [_routine('r2', 'Check links')];
      await tester.pumpAndSettle();
      expectOne(find.text(_unproven));
      await tap(tester, keep(1));
      expect(sent(card.host).last, 'manage agent-news-bot r1|r1 was made|v1');
    });
  }

  testWidgets('without the host nothing can be chosen until the list is read '
      'again', (tester) async {
    final card = await show(tester);
    await open(tester, ['r1']);
    final gate = card.host.gates['agentConfirmRoutines'] = Completer();
    await tester.tap(keep(1));
    await tester.pump();
    expect(canPress(tester, keep(1)), isFalse);
    card.state.failHost(_box, 'The connection closed.');
    gate.completeError('secret detail');
    await tester.pumpAndSettle();
    expectOne(find.text(_unproven));
    expectOne(
      find.text(
        'Liquid is not connected to Mac Mini. It reads the list again once '
        'connected.',
      ),
    );
    expect(tester.widget<Checkbox>(pick('r1')).onChanged, isNull);
    expect(canPress(tester, keep(1)), isFalse);
    expectOne(find.text('Close'));
    expectNone(find.textContaining('secret detail'));

    final again = FakeAgentHost(session: FakeSession())
      ..hostName = 'Mac Mini'
      ..agentList = card.host.agentList
      ..threadList = card.host.threadList
      ..arrivedList = [_news, _links];
    await card.state.addHost(_box, again);
    await tester.pumpAndSettle();
    expectOne(find.text(_nothing));
    expect(picked(tester, 'r1'), isTrue);
    expect(canPress(tester, keep(1)), isTrue);
    expect(sent(again), isEmpty);
    await tap(tester, keep(1));
    expect(sent(again), hasLength(1));
  });

  testWidgets('closing while the answer is open never hides that it got lost', (
    tester,
  ) async {
    final card = await show(tester);
    await open(tester, ['r1']);
    final gate = card.host.gates['agentConfirmRoutines'] = Completer();
    await tester.tap(keep(1));
    await tester.pump();
    await tap(tester, find.text('Close'));
    gate.completeError('secret detail');
    await tester.pumpAndSettle();
    expect(card.state.notice.value!.text, '$_unproven.');
  });

  testWidgets('without Full Access a managed routine is only shown, paused and '
      'deleted, each after asking', (tester) async {
    final card = await show(
      tester,
      permissions: .auto,
      arrived: [],
      tasks: [_routine('r1', 'Morning news')],
    );
    expectOne(
      find.text(
        'Liquid can only show, pause and delete these. news-bot does not have '
        'Full Access here.',
      ),
    );
    expectNone(find.byType(Switch));
    expectNone(find.byTooltip('Run now'));
    expectNone(find.byTooltip('Delivery'));
    await tester.tap(find.byKey(const Key('add-routine')), warnIfMissed: false);
    await tester.pumpAndSettle();
    expectNone(find.byType(ActionDialog));

    await tap(tester, find.text('Pause…'));
    expectOne(find.text('Pause “Morning news”?'));
    expectOne(
      find.text(
        'It stops running on Mac Mini. Liquid cannot turn it on again, because '
        'news-bot does not have Full Access there.',
      ),
    );
    await tap(tester, find.text('Cancel'));
    expect(card.session.calls, isNot(contains(startsWith('automation'))));
    await tap(tester, find.text('Pause…'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Pause'));
    expect(
      card.session.calls,
      contains('automation r1 r1 was made enabled=false'),
    );

    await tap(tester, find.text('Delete…'));
    expectOne(find.text('Delete “Morning news”?'));
    expectOne(
      find.text(
        'This deletes the routine on Mac Mini. Liquid cannot bring it back.',
      ),
    );
    await tap(tester, find.text('Cancel'));
    expect(card.host.calls, isNot(contains('delete r1 r1 was made')));
    await tap(tester, find.text('Delete…'));
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(card.host.calls, contains('delete r1 r1 was made'));

    card.state.thread.automations.value = [
      _routine('r1', 'Morning news', enabled: false),
    ];
    await tester.pumpAndSettle();
    expectNone(find.text('Pause…'));
    expectOne(find.text('Delete…'));
    expect(
      tester.getSemantics(find.text('Delete…')),
      isSemantics(
        label: 'Delete… Morning news',
        isButton: true,
        hasTapAction: true,
      ),
    );
  });

  for (final (action, button) in [
    ('Pause…', PrimaryButton),
    ('Delete…', DangerButton),
  ]) {
    testWidgets('$action spares a routine that was replaced while it asked', (
      tester,
    ) async {
      final card = await show(
        tester,
        permissions: .auto,
        arrived: [],
        tasks: [_routine('r1', 'Morning news')],
      );
      await tap(tester, find.text(action));
      card.state.thread.automations.value = [
        _routine('r1', 'Morning news').copyMade('later'),
      ];
      await tester.pumpAndSettle();
      await tap(
        tester,
        find.widgetWithText(button, action.replaceAll('…', '')),
      );
      expect(card.host.calls, isNot(contains('delete r1 r1 was made')));
      expect(card.session.calls, isNot(contains(startsWith('automation'))));
      expect(
        card.state.notice.value!.text,
        '“Morning news” changed. Check it again.',
      );
    });
  }
}
