import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/explorer.dart' show untitled;
import 'package:liquid/src/workspace/roles.dart' show otherAgents;

import 'automations_test.dart' show addAutomation, buttonFields;
import 'core_kit.dart';
import 'core_workspace.dart' show canEdit, canView;
import 'focus_kit.dart';
import 'row_agents_kit.dart' show assignOf;

Future<String> showBudget(WidgetTester tester, CoreKit kit) async {
  await kit.show(tester, [TablePart(expenses, fields: buttonFields)]);
  return kit.core.tables.single.id;
}

BridgeRoleSetup lastRole(CoreKit kit) => kit.applied(.setRole).last.roleSetup!;

void main() {
  testWidgets('Settings › Roles lists the templates and builds a Role from '
      'areas and Tables, one capability at a time', (tester) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    for (final name in ['Can manage', 'Can edit', 'Can suggest', 'Can view']) {
      expect(find.text(name), findsWidgets, reason: name);
    }
    await tap(tester, find.text('Can manage').first);
    final name = tester.widget<TextField>(find.byKey(const Key('role name')));
    expect(name.enabled, isFalse);

    await tap(tester, find.text('New Role'));
    expect(kit.applied(.createRole), hasLength(1));
    await tester.enterText(find.byKey(const Key('role name')), 'Budget');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(lastRole(kit).name, 'Budget');

    await tap(tester, find.byKey(const Key('token add grant')));
    await tap(tester, find.text('Expenses').last);
    final grant = lastRole(kit).grants.single;
    expect(
      (grant.kind, grant.id, grant.allows.read),
      (BridgeTargetKind.table, table, true),
    );
    await tap(tester, find.byKey(const Key('allow Apply 0')));
    expect(lastRole(kit).grants.single.allows.apply, isTrue);
    await tap(tester, find.byKey(const Key('remove grant 0')));
    expect(lastRole(kit).grants, isEmpty);

    await tap(tester, find.byKey(const Key('role actions')));
    await tap(tester, find.text('Delete Role'));
    expect(kit.applied(.removeRole), hasLength(1));
  });

  testWidgets('quick edits of a Role all count, and a refused one is taken '
      'back and named', (tester) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(tester, kit);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    await tap(tester, find.byKey(const Key('token add grant')));
    await tap(tester, find.text('Expenses').last);
    Finder box(String capability) => find.byKey(Key('allow $capability 0'));
    bool ticked(String capability) =>
        tester.widget<Checkbox>(box(capability)).value!;
    await tester.tap(box('Apply'));
    await tester.pump();
    await tester.tap(box('Comment'));
    await tester.pumpAndSettle();
    final stored = kit.core.ask(.roles).roles.last.setup.grants.single.allows;
    expect((stored.apply, stored.comment), (true, true));

    final answer = kit.core.gate = Completer();
    kit.core
      ..gatedKinds = {.setRole}
      ..refuseKinds = {.setRole};
    await tester.tap(box('Apply'));
    await tester.pump();
    expect(ticked('Apply'), isFalse);
    answer.complete();
    await tester.pumpAndSettle();
    expect((ticked('Apply'), ticked('Comment')), (true, true));
    final shell = tester.widget<AgentShell>(find.byType(AgentShell));
    expect(
      shell.state!.notices.value.single.text,
      'Liquid did not save this change: refused',
    );
  });

  testWidgets('Protect… opens at once and lists the Roles when they answer', (
    tester,
  ) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    kit.core.deferReads(.allows);
    await tester.tap(find.text('Protect…'));
    await tester.pump();
    expectOne(find.text('Protect “Expenses”?'));
    expectNone(find.byKey(const Key('keep $canEdit')));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('keep $canEdit')));
  });

  testWidgets('a Table is protected for the Roles chosen for it and shows a '
      'lock until it stops', (tester) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Protect…'));
    expectOne(find.text('Protect “Expenses”?'));
    expectOne(find.text('always'));
    await tap(tester, find.byKey(const Key('keep $canEdit')));
    await tap(tester, find.text('Protect'));
    final protect = kit.applied(.protectTable).single;
    expect(protect.block, table);
    expect(protect.roles, [canEdit]);
    expect(find.text('Protected'), findsWidgets);

    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Stop protecting'));
    expect(kit.applied(.unprotectTable), hasLength(1));
    expectNone(find.text('Protected'));
  });

  testWidgets('an App is a Role target: Apply runs the Actions ticked, and '
      'Propose is refused with its reason', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [
      const AppPart(
        'Fitness overview',
        actions: [
          BridgeAppAction(name: 'addWorkout', description: 'Adds a workout'),
          BridgeAppAction(name: 'hello', description: 'Says hi'),
        ],
      ),
    ]);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    await tap(tester, find.byKey(const Key('token add grant')));
    await tap(tester, find.text('Fitness overview').last);
    final grant = lastRole(kit).grants.single;
    expect(
      (grant.kind, grant.allows.read, grant.allows.apply),
      (BridgeTargetKind.app, true, false),
    );
    expect(grant.actions, isNull);
    expectNone(find.text('Actions'));
    expect(
      find.byTooltip('An App takes only Read and Apply'),
      findsNWidgets(4),
    );
    expect(
      tester
          .widget<Checkbox>(find.byKey(const Key('allow Propose 0')))
          .onChanged,
      isNull,
    );

    await tap(tester, find.byKey(const Key('allow Apply 0')));
    expect(lastRole(kit).grants.single.allows.apply, isTrue);
    expectOne(find.text('Adds a workout'));
    await tap(tester, find.byKey(const Key('action 0 hello')));
    expect(lastRole(kit).grants.single.actions, ['addWorkout']);
    await tap(tester, find.byKey(const Key('action 0 addWorkout')));
    expect(lastRole(kit).grants.single.actions, isEmpty);
    await tap(tester, find.byKey(const Key('action 0 hello')));
    expect(lastRole(kit).grants.single.actions, ['hello']);
    await tap(tester, find.byKey(const Key('action 0 addWorkout')));
    expect(lastRole(kit).grants.single.actions, isNull);
  });

  testWidgets('an Automation runs as the Role chosen for it and says what '
      'its Role does not allow', (tester) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    kit.change(mutation(.protectTable, block: table, roles: [canEdit]));
    final flagged = addAutomation(kit, 'Flag large expenses');
    kit.change(
      mutation(.setAutomationRole, automation: flagged, role: canEdit),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('sidebar automations')));
    expectOne(find.text('Can edit'));
    await tap(tester, find.text('Flag large expenses'));
    expectOne(find.text('allows every step'));

    final elsewhere = kit
        .change(
          mutation(
            .createRole,
            roleSetup: BridgeRoleSetup(
              name: 'This Page only',
              grants: [
                BridgeGrant(
                  kind: .page,
                  id: kit.page,
                  allows: const BridgeAllows(
                    read: true,
                    comment: false,
                    propose: false,
                    apply: false,
                    approve: false,
                    manage: false,
                  ),
                ),
              ],
              sensitive: const [],
            ),
          ),
        )
        .role;
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('token runs as')));
    await tap(tester, find.text('This Page only').last);
    final assigned = kit.applied(.setAutomationRole).single;
    expect((assigned.automation, assigned.role), (flagged, elsewhere));
    expectOne(find.text('allows no Read on Expenses'));
    expectOne(
      find.text(
        'This Automation cannot read “Expenses” until you choose a Role that '
        'can under “Runs as”.',
      ),
    );
  });

  testWidgets('an Automation that changes rows says that its Role does not '
      'let it until another is chosen', (tester) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    kit.change(
      mutation(.addField, block: table, text: 'Agent', fieldKind: .agent),
    );
    for (final (name, step) in [
      (
        'Sets',
        BridgeStep(
          kind: .set_,
          field: kit.id('amount'),
          value: cell(.number, number: 1),
          cells: const [],
        ),
      ),
      (
        'Assigns',
        BridgeStep(kind: .assign, assign: assignOf(), cells: const []),
      ),
    ]) {
      final made = addAutomation(kit, name, steps: [step]);
      kit.change(mutation(.setAutomationRole, automation: made, role: canView));
    }
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('sidebar automations')));
    final told = find.text(
      'This Automation cannot change rows in “Expenses” until you choose a '
      'Role that can under “Runs as”.',
    );
    for (final name in ['Sets', 'Assigns']) {
      await tap(tester, find.text(name));
      expectOne(told);
      final runsAs = find.byKey(const Key('token runs as'));
      await tester.ensureVisible(runsAs);
      await tester.pumpAndSettle();
      await tap(tester, runsAs);
      await tap(tester, find.text('Can edit').last);
      expectNone(told);
      expectOne(find.text('allows every step'));
      await tap(tester, find.byTooltip('All Automations'));
    }
  });

  testWidgets('Pages and Sources are Role targets, and a Source takes only '
      'Read', (tester) async {
    final kit = CoreKit();
    await showBudget(tester, kit);
    kit.core.addSource('bank-export.csv');
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    await tap(tester, find.byKey(const Key('token add grant')));
    expect(find.text(untitled), findsWidgets);
    await tap(tester, find.text('bank-export.csv').last);
    final grant = lastRole(kit).grants.single;
    expect((grant.kind, grant.allows.read), (BridgeTargetKind.source, true));
    for (final capability in [
      'Comment',
      'Propose',
      'Apply',
      'Approve',
      'Manage',
    ]) {
      expect(
        tester
            .widget<Checkbox>(find.byKey(Key('allow $capability 0')))
            .onChanged,
        isNull,
        reason: capability,
      );
    }
    expect(find.byTooltip('Sources are read-only'), findsNWidgets(5));
  });

  testWidgets('a Role names the sensitive changes that wait for an agent', (
    tester,
  ) async {
    final kit = CoreKit();
    await showBudget(tester, kit);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    expectOne(find.text('Sensitive changes'));
    expectOne(
      find.text('An agent’s sensitive change waits for your approval.'),
    );
    await tap(tester, find.byKey(const Key('sensitive deletion')));
    expect(lastRole(kit).sensitive, [
      BridgeSensitive.permission,
      BridgeSensitive.grant,
      BridgeSensitive.automation,
    ]);
    await tap(tester, find.byKey(const Key('sensitive deletion')));
    expect(lastRole(kit).sensitive, BridgeSensitive.values);
  });

  testWidgets(
    'other agents take a Role under Agents, as the built-in agent does',
    (tester) async {
      final kit = CoreKit();
      await showBudget(tester, kit);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, find.text('Roles'));
      expectOne(find.text('Other agents'));
      await tap(tester, find.byKey(const Key('token agent role')).last);
      expectOne(find.text('Reads, changes nothing.'));
      expectOne(find.text('Reads and comments, changes nothing else.'));
      expectOne(
        find.text('Every change to text and Tables waits for your Allow.'),
      );
      await tap(tester, find.text('Can view').last);
      final assigned = kit.applied(.setAgentRole).single;
      expect((assigned.agent, assigned.role), (otherAgents, canView));
    },
  );

  testWidgets('a Page is protected from its menu, which names what it keeps', (
    tester,
  ) async {
    final kit = CoreKit();
    await showBudget(tester, kit);
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('protect page')));
    final protect = kit.applied(.protectPage).single;
    expect(protect.page, kit.page);
    expect(protect.roles, isEmpty);
  });

  testWidgets('a Source is protected from its menu', (tester) async {
    final kit = CoreKit();
    await showBudget(tester, kit);
    final source = kit.core.addSource('bank-export.csv');
    await tester.pumpAndSettle();
    await tap(tester, find.text('bank-export.csv').first);
    await tap(tester, find.byKey(const Key('source actions')));
    await tap(tester, find.byKey(const Key('protect source')));
    expect(kit.applied(.protectSource).single.source, source);
  });
}
