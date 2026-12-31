import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/automation_role.dart' show RunsAs;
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
  testWidgets('a read-only Role cannot create a separate Page', (tester) async {
    final kit = CoreKit();
    final table = await showBudget(tester, kit);
    await kit.workspace.templates.save(kit.page);
    await tester.pumpAndSettle();
    final area = kit.core.areas.single;
    final template = kit.core.pagesOf(area.id).singleWhere((p) => p.template);
    final id = addAutomation(
      kit,
      'Create report',
      trigger: BridgeTrigger(kind: .rowAdded, table: table),
      steps: [
        BridgeStep(
          kind: .createPage,
          template: template.id,
          area: area.id,
          cells: const [],
        ),
      ],
    );
    kit.change(mutation(.setAutomationRole, automation: id, role: canView));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('sidebar automations')));
    await tap(tester, find.text('Create report'));
    final role = find.byType(RunsAs);
    expectOne(inside(role, find.textContaining('Apply')));
    expectOne(inside(role, find.textContaining(area.name)));
  });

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
    await pressDone(tester);
    expect(lastRole(kit).name, 'Budget');
    expect(
      tester.getSemantics(find.text('Assign…')),
      isSemantics(hasExpandedState: false),
    );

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

  testWidgets('a refused Role deletion names the Automation using it', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await showBudget(tester, kit);
    final id = addAutomation(kit, 'Publish budget');
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    final role = kit.workspace.roles.value.lastWhere(
      (role) => role.template == null,
    );
    kit.change(mutation(.setAutomationRole, automation: id, role: role.id));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('role actions')));
    await tap(tester, find.text('Delete Role'));
    expectOne(
      find.byWidgetPredicate(
        (w) =>
            w is Text &&
            w.data != 'Publish budget' &&
            (w.data?.contains('Publish budget') ?? false),
      ),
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
    await tapAndPump(tester, find.text('Protect…'));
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
    expectTexts(['Protect “Expenses”?', 'always']);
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
          AppAction(name: 'addWorkout', description: 'Adds a workout'),
          AppAction(name: 'hello', description: 'Says hi'),
        ],
      ),
    ]);
    await tap(tester, find.byTooltip('Settings'));
    await tapTexts(tester, ['Roles', 'New Role']);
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
    expect(tester.widget<Checkbox>(keyed('allow Propose 0')).onChanged, isNull);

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
    expectTexts([
      'allows no Read on Expenses',
      'This Automation cannot read “Expenses” until you choose a Role that '
          'can under “Runs as”.',
    ]);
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
    await tapTexts(tester, ['Roles', 'New Role']);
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
    await tapTexts(tester, ['Roles', 'New Role']);
    expectOne(find.text('Sensitive changes'));
    expectOne(mentioning(['sensitive change', 'approval']));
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
      expectOne(mentioning(['Reads', 'comments', 'nothing else']));
      expectOne(mentioning(['text', 'Tables', 'waits for your Allow']));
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
    final source = kit.core.addSource('bank-export.csv');
    await tester.pumpAndSettle();
    await tap(tester, find.text('bank-export.csv').first);
    await tap(tester, find.byKey(const Key('source actions')));
    await tap(tester, find.byKey(const Key('protect source')));
    expect(kit.applied(.protectSource).single.source, source);
  });
}
