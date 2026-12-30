import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/entry_switch.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

final _dialog = find.byKey(const Key('adjust tools'));

Future<void> _adjust(WidgetTester tester) async {
  await tap(tester, picker);
  await tap(tester, find.text('Adjust for this thread…'));
}

bool _on(WidgetTester tester, String name) =>
    tester.widget<EntrySwitch>(toolSwitch(name)).on;

List<(String, bool)> _switches(List<BridgeToolSwitch> switches) => [
  for (final tool in switches) (tool.name, tool.enabled),
];

void main() {
  testWidgets('a switch changes only this thread, the picker counts it and '
      'Reset undoes it', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    await _adjust(tester);
    expect(
      [for (final name in setSkills) _on(tester, name)],
      [true, true, false],
    );
    expectNone(find.text('Reset to Hiring'));
    final semantics = tester.ensureSemantics();
    expect(
      tester.getSemantics(toolSwitch('github')),
      isSemantics(
        label: 'github in this thread',
        hasToggledState: true,
        isToggled: false,
        isFocusable: true,
      ),
    );
    semantics.dispose();

    final gate = host.session.gates['setTools'] = Completer<void>();
    await tap(tester, toolSwitch('github'));
    expectOne(find.text('On here'));
    await tap(tester, toolSwitch('budget-check'));
    expectOne(find.text('Off here'));
    gate.complete();
    await tester.pumpAndSettle();
    final tools = host.session.tools!;
    expect(tools.setId, 'set-hiring');
    expect(_switches(tools.changes.skills), [('budget-check', false)]);
    expect(_switches(tools.changes.servers), [('github', true)]);

    await tap(tester, toolSwitch('budget-check'));
    expect(host.session.tools!.changes.skills, isEmpty);
    await tap(tester, find.text('Done'));
    expectOne(inPicker('Hiring'));
    expectOne(inPicker('· 1 change'));

    await _adjust(tester);
    await tap(tester, find.text('Reset to Hiring'));
    expect(_on(tester, 'github'), isFalse);
    expect(host.session.turned, [
      {'github': true},
      isEmpty,
      isEmpty,
      isEmpty,
    ]);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(_dialog);
    expectNone(inPicker('· 1 change'));
  });

  testWidgets('a skill and an MCP server with one name are switched apart', (
    tester,
  ) async {
    const entry = BridgeSetEntry(name: 'standup', id: 'server standup');
    final sets = hostSetsOf();
    final host = SetsHost(
      sets: BridgeHostSets(
        defaultSet: sets.defaultSet,
        sets: sets.sets,
        skills: sets.skills,
        servers: const [entry],
        liquidSkills: sets.liquidSkills,
      ),
    );
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    await _adjust(tester);
    await tap(tester, toolSwitch('standup', server: true));
    final changes = host.session.tools!.changes;
    expect(_switches(changes.servers), [('standup', true)]);
    expect(changes.skills, isEmpty);
    expect(_on(tester, 'standup'), isFalse);
  });

  testWidgets('Reset tells the host which servers it turns back on, and '
      'another set starts without changes', (tester) async {
    final host = SetsHost();
    const off = BridgeToolSwitch(name: 'playwright', enabled: false);
    const changes = BridgeToolChanges(skills: [], servers: [off]);
    final tools = toolsOf(set: 'set-everyday', changes: changes);
    await showThread(tester, host, tools: tools);
    await _adjust(tester);
    await tap(tester, find.text('Reset to Everyday'));
    expect(host.session.turned, [
      {'playwright': true},
    ]);
    await tap(tester, toolSwitch('github'));
    await key(tester, .escape);
    await tap(tester, picker);
    await tap(tester, row('Hiring'));
    expect(host.session.tools!.changes, noToolChanges);
  });

  testWidgets('a switch under No set keeps No set', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf());
    await _adjust(tester);
    await tap(tester, toolSwitch('github'));
    expect(host.session.calls, contains('tools noSet'));
  });

  testWidgets('the dialog closes its switches while the thread works and '
      'leaves with its thread', (tester) async {
    final other = FakeSession(id: 'thread-2')..tools = toolsOf();
    final host = SetsHost()
      ..threadList = [threadOf('thread-1'), threadOf('thread-2')]
      ..sessions['thread-2'] = other;
    final state = await showThread(
      tester,
      host,
      tools: toolsOf(set: 'set-hiring'),
    );
    await _adjust(tester);
    host.session.turnList = [runningTurn()];
    host.session.emit(event(.turnStarted, 1, turn: 1));
    await tester.pumpAndSettle();
    final semantics = tester.ensureSemantics();
    expect(
      tester.getSemantics(toolSwitch('github')),
      isSemantics(
        label: 'github in this thread',
        hasToggledState: true,
        isEnabled: false,
        isFocusable: false,
        hasTapAction: false,
      ),
    );
    await tap(tester, toolSwitch('github'));
    expect(_on(tester, 'github'), isFalse);
    semantics.dispose();
    expectOne(
      find.textContaining('The set can change once the current work finishes.'),
    );

    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(_dialog);
  });

  testWidgets('a server whose tools the set limits says so', (tester) async {
    const limited = BridgeHostSet(
      id: 'set-hiring',
      name: 'Hiring',
      skills: [],
      servers: ['github', 'playwright'],
      tools: [
        BridgeToolChoice(server: 'github', mode: .readOnly, tools: []),
        BridgeToolChoice(
          server: 'playwright',
          mode: .selected,
          tools: [
            BridgeToolSwitch(name: 'click', enabled: true),
            BridgeToolSwitch(name: 'open', enabled: false),
          ],
        ),
      ],
    );
    final host = SetsHost(sets: hostSetsOf(sets: const [limited]));
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    await _adjust(tester);
    expectOne(find.text('read only'));
    expectOne(find.text('1 of 2 tools'));
    await tap(tester, toolSwitch('github'));
    expectNone(find.text('read only'));
    expectOne(find.text('Off here'));
  });
}
