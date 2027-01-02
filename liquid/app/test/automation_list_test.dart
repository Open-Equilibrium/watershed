import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/routine_dialog.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/scheduled_tasks.dart';
import 'package:liquid/src/session/session_state.dart';

import 'automations_test.dart' show addAutomation, buttonFields;
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'scheduled_tasks_kit.dart';

BridgeWaitingRoutine _waiting(String id, String title, {bool starts = true}) =>
    BridgeWaitingRoutine(
      agent: 'agent-news-bot',
      arrived: BridgeArrivedRoutine(
        routine: scheduledTaskOf(id, title, enabled: false).automation,
        prompt: 'Read the feeds.',
        permissions: .fullAccess,
        came: true,
        starts: starts,
        proposed: false,
        version: 'v1',
      ),
    );

typedef _List = ({CoreKit kit, FakeAgentHost host, SessionState state});

Future<_List> _show(
  WidgetTester tester, {
  List<BridgeScheduledTask> tasks = const [],
  List<BridgeWaitingRoutine> waiting = const [],
  void Function(CoreKit kit)? rules,
}) async {
  final host = FakeAgentHost()
    ..hostName = 'Mac Mini'
    ..agentList = [
      agentOf('news-bot', thread: 'agent-thread'),
      agentOf('old-bot', thread: 'old-thread', permissions: .auto),
    ]
    ..scheduledTaskList = tasks
    ..waiting = waiting;
  final state = SessionState(host);
  await tester.pump();
  await state.agents.load();
  final kit = CoreKit(statusBar: true);
  await kit.show(tester, [
    const TablePart([], fields: buttonFields),
  ], session: state);
  rules?.call(kit);
  await tester.pumpAndSettle();
  await tap(tester, find.byKey(const Key('sidebar automations')));
  return (kit: kit, host: host, state: state);
}

List<String> _shown(WidgetTester tester) => [
  for (final widget in tester.allWidgets)
    if (widget case SettingsSectionTitle(:final title))
      '# $title'
    else if (widget
        case Semantics(
          properties: SemanticsProperties(:final label?, button: true),
        )
        when label.contains(', Runs on '))
      label.split(',').first,
];

void main() {
  testWidgets('rules of a Table and routines of an agent stand in one list, '
      'what needs a person first, and a switch moves no row', (tester) async {
    final shown = await _show(
      tester,
      tasks: [
        scheduledTaskOf('news', 'Morning news', thread: 'agent-thread'),
        scheduledTaskOf(
          'weekly',
          'Weekly report',
          thread: 'agent-thread',
          enabled: false,
          setup: setupOf(.fullAccess),
        ),
      ],
      waiting: [
        _waiting('weekly', 'Weekly report'),
        _waiting('notes', 'Release notes', starts: false),
      ],
      rules: (kit) => addAutomation(kit, 'Flag expenses'),
    );
    const listed = [
      '# Needs you 1',
      'Weekly report',
      '# On',
      'Flag expenses',
      'Morning news',
      '# Off',
      'Release notes',
    ];
    expect(_shown(tester), listed);

    await tap(tester, switchOf('Flag expenses'));
    expect(shown.kit.core.ask(.automations).automations.single.on_, isFalse);
    expect(_shown(tester), listed);
    expectNone(switchOf('Weekly report'));
    expectNone(find.bySemanticsLabel('Actions for Release notes'));
    await actOn(tester, 'Weekly report', 'Edit');
    await tap(tester, find.text('Save'));
    expectNone(find.byType(RoutineDialog));
    await actOn(tester, 'Weekly report', 'Delete…');
    await tap(tester, find.text('Delete').last);
    expect(shown.host.calls, contains('delete weekly weekly was made'));
    shown.host.calls.clear();
    await tap(tester, find.text('Weekly report'));
    expect(shown.host.calls, contains('open agent-thread'));
    expect(shown.host.calls.where((call) => call.contains('weekly')), isEmpty);
  });

  testWidgets('a rule that hands rows to an agent asks before it is switched '
      'on from the list', (tester) async {
    late String rule;
    final shown = await _show(
      tester,
      rules: (kit) => rule = addAutomation(
        kit,
        'Assign expenses',
        steps: [
          const BridgeStep(
            kind: .assign,
            cells: [],
            assign: BridgeAssign(
              host: fakeEnvironment,
              hostName: 'Mac Mini',
              agent: NamedAgent(id: 'agent-news-bot', name: 'news-bot'),
              task: 'Check it.',
            ),
          ),
        ],
      ),
    );
    bool on() => shown.kit.core
        .ask(.automations)
        .automations
        .singleWhere((known) => known.id == rule)
        .on_;
    await tap(tester, switchOf('Assign expenses'));
    await tap(tester, find.byKey(const Key('automation on')));
    expectOne(find.textContaining('message to news-bot on Mac Mini'));
    await tap(tester, find.text('Cancel'));
    expect(on(), isFalse);
    await tap(tester, find.byKey(const Key('automation on')));
    await tap(tester, find.text('Switch on'));
    expect(on(), isTrue);
  });
}
