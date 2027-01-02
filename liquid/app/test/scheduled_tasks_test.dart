import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/card_automations.dart' show scheduleLabel;
import 'package:liquid/src/agent/routine_dialog.dart';
import 'package:liquid/src/rust/api/database.dart' show deviceZone;
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

BridgeTaskSetup _setup({
  TaskDestination destination = .newThread,
  BridgeTaskWorkspace workspace = const BridgeTaskWorkspace(fromOrigin: false),
}) => BridgeTaskSetup(
  project: 'acme',
  destination: destination,
  workspace: workspace,
  model: choiceOf('claude-opus-5-5'),
  permissions: .supervised,
);

const _acme = TaskProject(
  id: 'acme',
  root: acmeRoot,
  title: 'Acme API',
  switchedOff: [],
);
const _site = TaskProject(
  id: 'site',
  root: '/work/site',
  title: 'Site',
  switchedOff: ['claudeAgent'],
);

final _onWebhook = BridgeSchedule(kind: .webhook, weekdays: const []);

final _triage = scheduledTaskOf(
  'a',
  'Triage',
  schedule: _onWebhook,
  delivery: null,
  setup: _setup(),
  webhook: const WebhookSettings(
    signature: WebhookSignature(
      header: 'x-hub-signature-256',
      encoding: 'hex',
      prefix: 'sha256=',
    ),
    filters: [
      WebhookFilter(
        path: 'body.action',
        test: .in_,
        values: ['opened', 'edited'],
      ),
    ],
  ),
);

void main() {
  test('schedule labels count distinct days and handle invalid values', () {
    String label(List<int> days) =>
        scheduleLabel(scheduleAt('07:30', days), null);
    expect(label([1, 1, 1, 1, 1]), label([1]));
    expect(label([5, 3, 1, 4, 2]), label([1, 2, 3, 4, 5]));
    expect(label([6, 0, 1, 2, 3, 4, 5]), label([]));
    expect(label([7]), isNot(label([])));
  });

  late FakeAgentHost mac;
  late FakeAgentHost mini;
  late SessionState state;

  Future<void> show(
    WidgetTester tester,
    List<BridgeScheduledTask> onMac, [
    List<BridgeScheduledTask>? onMini,
  ]) async {
    mac = FakeAgentHost()
      ..scheduledTaskList = onMac
      ..taskProjectList = [_site, _acme]
      ..providerList = [
        providerOf(),
        providerOf(
          instance: 'codex',
          name: 'Codex',
          models: [modelOf('gpt', 'GPT')],
        ),
      ];
    state = SessionState(mac)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    if (onMini != null) {
      mini = FakeAgentHost()
        ..environment = 'mini'
        ..taskTimeZone = 'America/New_York'
        ..scheduledTaskList = onMini
        ..taskProjectList = [_site];
      await state.addHost('mini.local', mini);
    }
    await pumpAutomations(tester, state);
  }

  Future<void> create(WidgetTester tester, [String start = 'At a time']) async {
    await tap(tester, find.text('New Automation'));
    await tap(tester, find.text(start));
  }

  testWidgets('the tasks of every agent host are listed, and each acts on its '
      'own host', (tester) async {
    await show(
      tester,
      [scheduledTaskOf('a', 'Morning', thread: 'thread-1')],
      [scheduledTaskOf('b', 'Digest', lastRun: .failed, failure: 'No model')],
    );
    expectOne(find.text(state.hostNameOf('mini.local')));
    expectNone(find.textContaining('Read the feeds'));
    expectOne(find.text('Failed'));
    expectOne(find.text('No model'));

    await actOn(tester, 'Digest', 'Run now');
    await tap(tester, switchOf('Digest'));
    expect(
      mini.calls,
      containsAllInOrder(['run b b was made', 'pause b b was made']),
    );
    expect(mac.calls.where((call) => call.endsWith(' a')), isEmpty);

    mini.taskNews.add([scheduledTaskOf('b', 'Digest', lastRun: .queued)]);
    await tester.pumpAndSettle();
    expectOne(find.text('Queued'));
    expectNone(find.text('No model'));
  });

  testWidgets('a list that may miss routines says so for its host alone, '
      'until it cannot be read', (tester) async {
    await show(tester, const [], const []);
    mac.mayMiss = const [
      MissingRoutines(
        agent: 'agent-news-bot',
        title: 'news-bot',
        unfinished: false,
      ),
    ];
    mac.taskNews.add(const []);
    await tester.pumpAndSettle();
    expectOne(mentioning(['news-bot', 'may be missing']));
    mac.taskNews.addError('T3 is gone.');
    await tester.pumpAndSettle();
    expect(state.scheduledTasks.hosts.first.mayMiss, isEmpty);
  });

  testWidgets('fixed times identify a distant host in the list and editor', (
    tester,
  ) async {
    await show(tester, [], [scheduledTaskOf('a', 'Morning')]);
    final place = find.textContaining('New York');
    final distant = deviceZone() != 'America/New_York';
    expect(place, distant ? findsOneWidget : findsNothing);
    await actOn(tester, 'Morning', 'Open');
    expect(
      find.descendant(of: find.byType(RoutineDialog), matching: place),
      distant ? findsOneWidget : findsNothing,
    );
  });

  testWidgets('a one-time edit follows the host from winter to summer', (
    tester,
  ) async {
    await show(tester, [], [
      scheduledTaskOf(
        'a',
        'Morning',
        schedule: BridgeSchedule(
          kind: .once,
          runAt: '2027-01-15T14:00:00Z',
          weekdays: const [],
        ),
        delivery: null,
      ),
    ]);
    await actOn(tester, 'Morning', 'Open');
    final at = find.widgetWithText(TextField, '2027-01-15 09:00');
    expectOne(at);
    expect(
      find.textContaining('New York'),
      deviceZone() == 'America/New_York' ? findsNothing : findsOneWidget,
    );
    final controller = tester.widget<TextField>(at).controller;
    final field = find.byWidgetPredicate(
      (w) => w is TextField && w.controller == controller,
    );
    for (final time in ['2027-03-14 02:30', '2027-11-07 01:30']) {
      await tester.enterText(field, time);
      await tap(tester, find.text('Save'));
      expect(mini.taskEdits, isEmpty);
    }
    await tester.enterText(field, '2027-07-15 09:00');
    await tap(tester, find.text('Save'));
    expect(
      DateTime.parse(mini.taskEdits.single.schedule!.runAt!),
      DateTime.utc(2027, 7, 15, 13),
    );
  });

  testWidgets('invalid days stay untouched until a new day is selected', (
    tester,
  ) async {
    await show(tester, [
      scheduledTaskOf(
        'a',
        'Morning',
        schedule: scheduleAt('07:30', [0, 1, 2, 3, 4, 5, 7]),
      ),
    ]);
    await actOn(tester, 'Morning', 'Open');
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'Read more.',
    );
    await tap(tester, find.text('Save'));
    expect(mac.taskEdits.single.schedule, isNull);
    await actOn(tester, 'Morning', 'Open');
    await tap(tester, find.text('Sun'));
    await tap(tester, find.text('Save'));
    expect(mac.taskEdits.last.schedule!.weekdays, [0]);
  });

  testWidgets('editing starts from what the task holds and sends only what the '
      'person touched, also when the task changed meanwhile', (tester) async {
    final once = BridgeSchedule(
      kind: .once,
      runAt: '2026-12-24T09:00:30Z',
      weekdays: const [],
    );
    await show(tester, [
      scheduledTaskOf('a', 'Morning', schedule: once, delivery: null),
      scheduledTaskOf('b', 'Digest'),
    ]);
    await actOn(tester, 'Morning', 'Open');
    expectNone(find.text('Steer or start'));
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'Read the news.',
    );
    mac.taskNews.add([
      scheduledTaskOf(
        'a',
        'Evening',
        schedule: scheduleAt('19:00', const []),
        delivery: null,
      ),
      scheduledTaskOf('b', 'Digest'),
    ]);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
    expect(
      mac.taskEdits.single,
      const BridgeTaskEdit(prompt: 'Read the news.'),
    );
    expectNone(find.text('Edit Automation'));

    await actOn(tester, 'Digest', 'Open');
    expectOne(find.text('07:30'));
    await tap(tester, find.text('Fri'));
    await tap(tester, find.text('Save'));
    final edit = mac.taskEdits.last;
    expect(edit.schedule!.timeOfDay, '07:30');
    expect([for (final day in edit.schedule!.weekdays) day.toInt()], [1, 3, 5]);
    expect((edit.title, edit.prompt, edit.delivery), (null, null, null));

    mac.failures['editScheduledTask'] = 'The task is gone.';
    await actOn(tester, 'Digest', 'Open');
    await tap(tester, find.text('Save'));
    expectOne(find.text('Edit Automation'));
    expect(state.notice.value!.text, contains('The task is gone.'));
  });

  testWidgets('an open edit waits for the same host to reconnect', (
    tester,
  ) async {
    final tasks = [scheduledTaskOf('b', 'Digest')];
    await show(tester, const [], tasks);
    await actOn(tester, 'Digest', 'Open');
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'Daily news',
    );
    await state.removeHost('mini.local');
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
    expect(mini.taskEdits, isEmpty);
    expect(state.notice.value?.text, contains('not connected'));
    final other = FakeAgentHost()
      ..environment = 'other'
      ..scheduledTaskList = tasks;
    await state.addHost('mini.local', other);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
    expect(other.taskEdits, isEmpty);
    final back = FakeAgentHost()
      ..environment = 'mini'
      ..scheduledTaskList = tasks;
    await state.addHost('mini.local', back);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Save'));
    expect(back.taskEdits.single.prompt, 'Daily news');
  });

  testWidgets('a host whose tasks cannot be read says why and is asked again', (
    tester,
  ) async {
    await show(tester, const []);
    await tester.pumpWidget(const SizedBox());
    mac.failures['scheduledTasks'] = 'T3 is too old.';
    await pumpAutomations(tester, state);
    expectOne(find.textContaining('T3 is too old.'));
    mac
      ..failures.clear()
      ..scheduledTaskList = [scheduledTaskOf('a', 'Morning')];
    await tap(tester, find.text('Try again'));
    expectOne(find.text('Morning'));
  });

  testWidgets('without Full Access the task of an agent is only paused and '
      'deleted, and pausing asks first', (tester) async {
    await show(tester, const []);
    mac.agentList = [
      agentOf(
        'news-bot',
        title: 'Avalon',
        thread: 'agent-thread',
        permissions: .auto,
      ),
    ];
    await state.agents.load();
    void list({bool enabled = true, String thread = 'agent-thread'}) =>
        mac.taskNews.add([
          scheduledTaskOf('a', 'Morning', thread: thread, enabled: enabled),
        ]);
    list();
    await tester.pumpAndSettle();

    final toggle = find.byType(Switch);
    await tap(tester, toggle);
    expectOne(find.text('Pause “Morning”?'));
    expectOne(
      find.text(
        'It stops running on ${state.hostNameOf(null)}. Liquid cannot turn it '
        'on again, because Avalon does not have Full Access there.',
      ),
    );
    await tap(tester, find.text('Cancel'));
    expect(mac.calls, isNot(contains(startsWith('pause'))));
    await tap(tester, toggle);
    await tap(tester, find.text('Pause'));
    expect(mac.calls, contains('pause a a was made'));

    list(enabled: false);
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(toggle).onChanged, isNull);

    final before = mac.calls.length;
    await tap(tester, find.bySemanticsLabel('Actions for Morning'));
    await tester.tap(find.text('Run now'), warnIfMissed: false);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    await actOn(tester, 'Morning', 'Open');
    expectNone(find.byKey(const Key('routine-prompt')));
    expectOne(find.textContaining('Read the feeds of Morning.'));
    await tap(tester, find.text('Close'));
    expect(mac.calls, hasLength(before));
    await actOn(tester, 'Morning', 'Delete…');
    expectOne(
      find.text(
        'This deletes the Automation on ${state.hostNameOf(null)}. Liquid cannot '
        'bring it back.',
      ),
    );
    await tap(tester, find.text('Delete').last);
    expect(mac.calls, contains('delete a a was made'));

    list(thread: 'other');
    await tester.pumpAndSettle();
    await tap(tester, toggle);
    expectNone(find.text('Pause “Morning”?'));
  });

  Future<void> pick(WidgetTester tester, String setting, String choice) async {
    final button = find.bySemanticsLabel(RegExp('^$setting: '));
    await tester.ensureVisible(button);
    await tap(tester, button);
    await tap(tester, find.text(choice).last);
  }

  testWidgets('a new task without a persistent agent starts like a new thread '
      'with Full Access', (tester) async {
    await show(tester, const []);
    await create(tester);
    expectOne(find.bySemanticsLabel('Project: Acme API'));
    expectOne(find.bySemanticsLabel('Destination: New thread each run'));
    expectOne(find.bySemanticsLabel('Workspace: Create a new worktree'));
    expectOne(find.bySemanticsLabel('Base branch: main, from origin'));
    expectOne(find.text('Claude Opus 5.5'));
    expectNone(find.byKey(const Key('permissions')));
    expectNone(find.text('Steer or start'));

    await tap(tester, find.text('Create Automation'));
    expectOne(find.text('Enter a prompt.'));
    await tester.enterText(
      find.byKey(const Key('routine-prompt')),
      'Triage the issues.',
    );
    await pick(tester, 'Workspace', 'Use a specific checkout');
    await tap(tester, find.text('Create Automation'));
    expectOne(
      find.text('Enter the path of the checkout to run in.').hitTestable(),
    );
    await tester.enterText(find.byKey(const Key('task-checkout')), '/work/two');
    await pick(
      tester,
      'Destination',
      'One thread, continuing the conversation',
    );
    await tester.ensureVisible(find.text('Steer or start'));
    await tap(tester, find.text('Steer or start'));
    mac.failures['addScheduledTask'] = 'The connection closed.';
    final saving = mac.gates['addScheduledTask'] = Completer<void>();
    await tap(tester, find.text('Create Automation'));
    await tester.sendKeyEvent(.escape);
    await tester.tapAt(const Offset(2, 2));
    saving.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Create Automation'));
    await tap(tester, find.text('Create Automation'));
    expect(mac.taskIds, [isNotEmpty, mac.taskIds.first]);
    expect(
      mac.calls,
      contains('add Triage the issues. fixedTime steerOrStart'),
    );
    final setup = mac.newTasks.last.setup;
    expect(setup.project, 'acme');
    expect(setup.destination, TaskDestination.continue_);
    expect(
      setup.workspace,
      const BridgeTaskWorkspace(fromOrigin: false, path: '/work/two'),
    );
    expect(setup.model.model, 'claude-opus-5-5');
    expect(setup.permissions, BridgePermissions.fullAccess);
    expectNone(find.text('Create Automation'));
  });

  testWidgets('a new task runs on the chosen agent host with a provider its '
      'project allows', (tester) async {
    await show(tester, const [], const []);
    mini.providerList = [
      providerOf(),
      providerOf(
        instance: 'codex',
        name: 'Codex',
        models: [modelOf('gpt', 'GPT')],
      ),
    ];
    mini.failures['taskProjects'] = 'T3 is busy.';
    await create(tester);
    await pick(tester, 'Runs on', state.hostNameOf('mini.local'));
    expectOne(find.textContaining('T3 is busy.'));
    mini = FakeAgentHost()
      ..environment = 'mini'
      ..providerList = mini.providerList
      ..taskProjectList = [_site];
    await state.addHost('mini.local', mini);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Try again'));
    expectOne(find.bySemanticsLabel('Project: Site'));
    expectOne(find.text('GPT'));
    await tester.enterText(find.byKey(const Key('routine-prompt')), 'Build.');
    await tap(tester, find.text('Create Automation'));
    expect(mac.newTasks, isEmpty);
    expect(mini.newTasks.single.setup.model.instance, 'codex');
    expect(
      mini.newTasks.single.setup.workspace,
      const BridgeTaskWorkspace(base: 'main', fromOrigin: true),
    );
  });

  testWidgets('a webhook task shows its address and signature, asks before the '
      'address changes, and checks its filters', (tester) async {
    await show(tester, [_triage]);
    expectOne(find.text('listening'));
    await actOn(tester, 'Triage', 'Open');
    expectOne(find.textContaining('/api/hooks/a/token-0'));
    expectOne(find.text('x-hub-signature-256'));
    expectOne(find.text('opened, edited'));

    await tap(tester, find.text('Rotate…'));
    expectOne(find.text('The current URL stops working.'));
    await tap(tester, find.text('Cancel').last);
    expect(mac.calls, isNot(contains('rotate a')));
    await tap(tester, find.text('Rotate…'));
    await tap(tester, find.text('Rotate'));
    expectOne(find.textContaining('/api/hooks/a/token-1'));

    final answer = mac.gates['renewTaskWebhook'] = Completer();
    mac.failures['renewTaskWebhook'] = 'The connection closed.';
    await tap(tester, find.text('Rotate…'));
    await tester.tap(find.text('Rotate'));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Rotate…'), findsNothing);
    expect(find.textContaining('/api/hooks/a/'), findsNothing);
    answer.complete();
    await tester.pumpAndSettle();
    expectOne(find.textContaining('/api/hooks/a/token-2'));
    expectOne(find.text('Rotate…'));

    await tap(tester, find.text('Add filter'));
    await tap(tester, find.text('Save'));
    expectOne(
      find.text(
        'Filter 2 needs a path under body, headers or query, and a value.',
      ),
    );
    await tester.enterText(
      find.byKey(const Key('filter-2-path')),
      'headers.x-event',
    );
    await pick(tester, 'Test of filter 2', 'exists');
    await tester.ensureVisible(find.byTooltip('Remove filter 1'));
    await tap(tester, find.byTooltip('Remove filter 1'));
    await tap(tester, find.text('Save'));
    final edit = mac.taskEdits.single;
    expect((edit.schedule, edit.prompt, edit.permissions), (null, null, null));
    final filter = edit.filters!.single;
    expect((filter.path, filter.test), ('headers.x-event', FilterTest.exists));
    expect(filter.values, isEmpty);
  });

  testWidgets('a task asked for from its message opens with every field', (
    tester,
  ) async {
    await show(tester, const []);
    await tester.pumpWidget(const SizedBox());
    mac.scheduledTaskList = [_triage];
    state.taskAsked.value = (address: null, task: 'a');
    await pumpAutomations(tester, state);
    expectOne(find.text('Edit Automation'));
    expectOne(find.widgetWithText(TextField, 'Read the feeds of Triage.'));
    expectOne(find.bySemanticsLabel('Project: Acme API'));
    expectOne(find.bySemanticsLabel(RegExp('^Destination: ')));
    expectNone(find.byKey(const Key('permissions')));
    expectOne(find.textContaining('/api/hooks/a/token-0'));
    expectOne(find.text('x-hub-signature-256'));
    expectOne(find.text('opened, edited'));
  });

  testWidgets('a saved filter keeps its values unless its row is edited', (
    tester,
  ) async {
    const names = WebhookFilter(
      path: 'body.author',
      test: .in_,
      values: ['Smith, Jane', ' Lee'],
    );
    await show(tester, [
      scheduledTaskOf(
        'a',
        'Triage',
        schedule: _onWebhook,
        delivery: null,
        setup: _setup(),
        webhook: const WebhookSettings(filters: [names]),
      ),
    ]);
    await actOn(tester, 'Triage', 'Open');
    await tap(tester, find.text('Add filter'));
    await tester.enterText(find.byKey(const Key('filter-2-path')), 'body.kind');
    await tester.enterText(find.byKey(const Key('filter-2-value')), 'bug');
    await tap(tester, find.text('Save'));
    expect(mac.taskEdits.single.filters!.first, names);
    expect(mac.taskEdits.single.filters!.last.values, ['bug']);
    expect(mac.taskEdits.single.model, isNull);
  });

  final signatureSwitch = find.byKey(const Key('signature-required'));
  const secretKey = Key('signature-secret');

  testWidgets('a new webhook task takes its signing secret once, keeps it out '
      'of sight and drops it when saved', (tester) async {
    await show(tester, const []);
    await create(tester, 'On a webhook');
    await tester.ensureVisible(signatureSwitch);
    await tap(tester, signatureSwitch);
    expectOne(find.text('Shared secret'));
    await tap(tester, find.text('Create Automation'));
    expectOne(find.text('Enter the signature header and secret.'));
    expect(mac.newTasks, isEmpty);

    await tester.ensureVisible(find.byKey(secretKey));
    await tester.enterText(find.byKey(secretKey), 'fake-signing-secret');
    await tester.pump();
    final typed = tester.widget<EditableText>(
      find.descendant(
        of: find.byKey(secretKey),
        matching: find.byType(EditableText),
      ),
    );
    expect(typed.obscureText, isTrue);
    expect(find.byTooltip('Show Signing secret'), findsNothing);
    expect(
      semanticsText(tester.getSemantics(find.byType(RoutineDialog))),
      isNot(contains('fake-signing-secret')),
    );
    mac.failures['addScheduledTask'] = 'The connection closed.';
    await tap(tester, find.text('Create Automation'));
    await tap(tester, find.text('Create Automation'));
    for (final task in mac.newTasks) {
      final BridgeSignatureEdit(:check, :secret) = task.signature!;
      expect(
        check,
        const WebhookSignature(
          header: 'x-hub-signature-256',
          encoding: 'hex',
          prefix: 'sha256=',
        ),
      );
      expect(secret!.value, 'fake-signing-secret');
    }
    expect(mac.newTasks, hasLength(2));
    expect(typed.controller.text, isEmpty);
    expectOne(find.textContaining('/api/hooks/task-8/'));
    expect(
      '${mac.calls} ${[for (final said in state.notices.value) said.text]}',
      isNot(contains('fake-signing-secret')),
    );
  });

  testWidgets('a set signing secret is replaced only by a new one, and a save '
      'that ends the check asks first', (tester) async {
    const signature = WebhookSignature(
      header: 'x-signature',
      encoding: 'hex',
      prefix: '',
    );
    await show(tester, [
      scheduledTaskOf(
        'a',
        'Triage',
        schedule: _onWebhook,
        delivery: null,
        setup: _setup(),
        webhook: const WebhookSettings(signature: signature, filters: []),
      ),
    ]);
    Future<void> save(void Function() expected) async {
      await tap(tester, find.text('Save'));
      expected();
    }

    await actOn(tester, 'Triage', 'Open');
    expectOne(find.text('Unchanged'));
    expectOne(find.textContaining('A signing secret is set'));
    await save(() => expect(mac.taskEdits.last.signature, isNull));

    await actOn(tester, 'Triage', 'Open');
    await tester.ensureVisible(find.text('base64'));
    await tap(tester, find.text('base64'));
    await save(() {
      final sent = mac.taskEdits.last.signature!;
      expect((sent.check!.encoding, sent.secret), ('base64', null));
    });

    await actOn(tester, 'Triage', 'Open');
    await tester.enterText(find.byKey(secretKey), 'fake-new-secret');
    await save(() {
      final sent = mac.taskEdits.last.signature!;
      expect((sent.check, sent.secret!.value), (signature, 'fake-new-secret'));
    });

    for (final end in [signatureSwitch, find.text('Every')]) {
      final saved = mac.taskEdits.length;
      await actOn(tester, 'Triage', 'Open');
      await tester.ensureVisible(end);
      await tap(tester, end);
      await tap(tester, find.text('Save'));
      expectOne(find.text('End the signature check?'));
      await tap(tester, find.text('Cancel').last);
      expect(mac.taskEdits, hasLength(saved));
      await tap(tester, find.text('Save'));
      await tap(tester, find.text('End signature check'));
      expect(mac.taskEdits, hasLength(saved + 1));
    }
    final [bySwitch, byKind] = mac.taskEdits.sublist(3);
    expect(
      bySwitch.signature,
      isA<BridgeSignatureEdit>().having((edit) => edit.check, 'check', isNull),
    );
    expect(
      (byKind.schedule!.kind, byKind.signature),
      (ScheduleKind.interval, null),
    );
  });

  testWidgets('a webhook whose settings cannot be read asks before another '
      'schedule, since that may end a signature check', (tester) async {
    await show(tester, [
      scheduledTaskOf(
        'a',
        'Triage',
        schedule: _onWebhook,
        delivery: null,
        setup: _setup(),
      ),
    ]);
    await actOn(tester, 'Triage', 'Open');
    await tester.enterText(find.byKey(const Key('routine-prompt')), 'Look.');
    await tap(tester, find.text('Save'));
    expect(mac.taskEdits.single.prompt, 'Look.');

    await actOn(tester, 'Triage', 'Open');
    await tap(tester, find.text('Every'));
    await tap(tester, find.text('Save'));
    expectOne(find.text('This may end a signature check'));
    await tap(tester, find.text('Cancel').last);
    expect(mac.taskEdits, hasLength(1));
    await tap(tester, find.text('Save'));
    await tap(tester, find.text('Change schedule'));
    expect(mac.taskEdits.last.schedule!.kind, ScheduleKind.interval);
  });

  testWidgets('the deliveries of a webhook task say what became of each '
      'request and open it', (tester) async {
    await show(tester, [
      scheduledTaskOf('a', 'Triage', schedule: _onWebhook, delivery: null),
    ]);
    BridgeWebhookRequest request(
      String id,
      String outcome, {
      String? error,
      List<String> missing = const [],
      String? prompt,
    }) => BridgeWebhookRequest(
      delivery: WebhookDelivery(
        id: id,
        method: 'POST',
        outcome: outcome,
        signatureVerified: prompt != null,
        pending: false,
        missing: missing,
        error: error,
      ),
      query: '',
      headers: const [BridgeWebhookHeader(name: 'x-event', value: 'issues')],
      body: '{"action":"$id"}',
      truncated: prompt != null,
      prompt: prompt,
    );
    await actOn(tester, 'Triage', 'Deliveries');
    expectOne(find.text('No requests yet.'));
    mac.requestList = [
      request('opened', 'accepted', prompt: 'Handle it.', missing: ['body.id']),
      request('closed', 'filtered', error: 'body.action did not match'),
      request('forged', 'rejected_signature'),
      request('later', 'some_new_outcome'),
    ];
    await tap(tester, find.text('Refresh'));
    for (final shown in [
      'Ran',
      '1 empty placeholder',
      'Filtered',
      'body.action did not match',
      'Bad signature',
      'some new outcome',
    ]) {
      expectOne(find.text(shown));
    }
    await tap(tester, find.text('Ran'));
    expectOne(find.text('Handle it.'));
    expectOne(find.text('Signature verified'));
    expectOne(find.text('Empty placeholders: body.id'));
    expectOne(find.text('x-event: issues'));
    expectOne(find.text('Body (truncated)'));
    await tap(tester, find.text('Back'));
    await tap(tester, find.text('Filtered'));
    expectOne(find.text('No run was started for this request.'));
    await tap(tester, find.text('Back'));
    mac.failures['taskDeliveries'] = 'T3 is busy.';
    await tap(tester, find.text('Refresh'));
    expectOne(find.textContaining('T3 is busy.'));
  });
}
