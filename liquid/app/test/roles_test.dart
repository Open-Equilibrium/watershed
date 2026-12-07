import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/explorer.dart' show untitled;
import 'package:liquid/src/workspace/history_dialog.dart' show actorName;
import 'package:liquid/src/workspace/roles.dart' show otherAgents;
import 'package:liquid/src/session/agents_state.dart' show HostAgent;
import 'package:liquid/src/workspace/workspace_state.dart';

import 'automations_test.dart' show buttonFields, flagLarge;
import 'fake_backend.dart' show agentOf;
import 'fake_workspace.dart';
import 'page_kit.dart';
import 'focus_kit.dart';

Future<String> showBudget(WidgetTester tester, PageKit kit) async {
  await kit.show(tester, [TablePart(expenses, fields: buttonFields)]);
  return kit.fake.databases.keys.single;
}

BridgeRoleSetup lastRole(PageKit kit) =>
    kit.applied(BridgeMutationKind.setRole).last.roleSetup!;

void main() {
  testWidgets('Settings › Roles lists the templates and builds a Role from '
      'areas and Tables, one capability at a time', (tester) async {
    final kit = PageKit();
    final table = await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    for (final name in ['Can manage', 'Can edit', 'Can view']) {
      expect(find.text(name), findsWidgets, reason: name);
    }
    await tap(tester, find.text('Can manage').first);
    final name = tester.widget<TextField>(find.byKey(const Key('role name')));
    expect(name.enabled, isFalse);

    await tap(tester, find.text('New Role'));
    expect(kit.applied(BridgeMutationKind.createRole), hasLength(1));
    await tester.enterText(find.byKey(const Key('role name')), 'Budget');
    await tester.testTextInput.receiveAction(TextInputAction.done);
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
    expect(kit.applied(BridgeMutationKind.removeRole), hasLength(1));
  });

  testWidgets('a Table is protected for the Roles chosen for it and shows a '
      'lock until it stops', (tester) async {
    final kit = PageKit();
    final table = await showBudget(tester, kit);
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Protect…'));
    expect(find.text('Protect “Expenses”?'), findsOneWidget);
    expect(find.text('always'), findsOneWidget);
    await tap(tester, find.byKey(const Key('keep $canEdit')));
    await tap(tester, find.text('Protect'));
    final protect = kit.applied(BridgeMutationKind.protectTable).single;
    expect(protect.block, table);
    expect(protect.roles, [canEdit]);
    expect(find.text('Protected'), findsWidgets);

    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Stop protecting'));
    expect(kit.applied(BridgeMutationKind.unprotectTable), hasLength(1));
    expect(find.text('Protected'), findsNothing);
  });

  testWidgets('two grant edits before the Roles list refreshes both stay', (
    tester,
  ) async {
    final kit = PageKit();
    final table = await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    await tap(tester, find.byKey(const Key('token add grant')));
    await tap(tester, find.text('Expenses').last);
    kit.fake.deferredKinds = {BridgeQueryKind.roles};
    kit.fake.deferred = [];
    await tap(tester, find.byKey(const Key('allow Apply 0')));
    await tap(tester, find.byKey(const Key('allow Approve 0')));
    final grant = lastRole(kit).grants.single;
    expect(
      (grant.kind, grant.id, grant.allows.apply, grant.allows.approve),
      (BridgeTargetKind.table, table, true, true),
    );
    for (final release in [...kit.fake.deferred!]) {
      release.complete();
    }
    await tester.pumpAndSettle();
  });

  testWidgets('an incoming rename of the open Role replaces the name in the '
      'field', (tester) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    final role = kit.fake.roles.last.id;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setRole,
        role: role,
        roleSetup: const BridgeRoleSetup(
          name: 'Renamed elsewhere',
          grants: [],
          sensitive: BridgeSensitive.values,
        ),
      ),
    );
    await tester.pumpAndSettle();
    final name = tester.widget<TextField>(find.byKey(const Key('role name')));
    expect(name.controller!.text, 'Renamed elsewhere');
  });

  testWidgets('an incoming rename leaves a name being typed alone', (
    tester,
  ) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    final role = kit.fake.roles.last.id;
    await tester.enterText(find.byKey(const Key('role name')), 'Typed');
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setRole,
        role: role,
        roleSetup: const BridgeRoleSetup(
          name: 'Renamed elsewhere',
          grants: [],
          sensitive: BridgeSensitive.values,
        ),
      ),
    );
    await tester.pumpAndSettle();
    final name = tester.widget<TextField>(find.byKey(const Key('role name')));
    expect(name.controller!.text, 'Typed');
  });

  testWidgets('an App is a Role target: Apply runs the Actions ticked, and '
      'Propose is refused with its reason', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [
      const AppPart(
        'Fitness overview',
        actions: [
          BridgeAppAction(name: 'addWorkout', description: 'Adds a workout'),
          BridgeAppAction(name: 'hello', description: 'Says hi'),
        ],
      ),
    ]);
    await tap(tester, find.text('Settings'));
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
    expect(find.text('Actions'), findsNothing);
    expect(
      find.byTooltip('An App takes only Read and Apply'),
      findsNWidgets(3),
    );
    expect(
      tester
          .widget<Checkbox>(find.byKey(const Key('allow Propose 0')))
          .onChanged,
      isNull,
    );

    await tap(tester, find.byKey(const Key('allow Apply 0')));
    expect(lastRole(kit).grants.single.allows.apply, isTrue);
    expect(find.text('Adds a workout'), findsOneWidget);
    await tap(tester, find.byKey(const Key('action 0 hello')));
    expect(lastRole(kit).grants.single.actions, ['addWorkout']);
    await tap(tester, find.byKey(const Key('action 0 addWorkout')));
    expect(lastRole(kit).grants.single.actions, isEmpty);
    await tap(tester, find.byKey(const Key('action 0 hello')));
    expect(lastRole(kit).grants.single.actions, ['hello']);
    await tap(tester, find.byKey(const Key('action 0 addWorkout')));
    expect(lastRole(kit).grants.single.actions, isNull);
  });

  testWidgets(
    'an App created while Roles is open is offered as a Role target',
    (tester) async {
      final kit = PageKit();
      await showBudget(tester, kit);
      await tap(tester, find.text('Settings'));
      await tap(tester, find.text('Roles'));
      await tap(tester, find.text('New Role'));
      kit.fake.apps.add(
        BridgeAppEntry(id: 'app1', page: kit.page, name: 'Fitness overview'),
      );
      kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.apps));
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(const Key('token add grant')));
      await tap(tester, find.text('Fitness overview').last);
      final grant = lastRole(kit).grants.single;
      expect((grant.kind, grant.id), (BridgeTargetKind.app, 'app1'));
    },
  );

  testWidgets('an Automation runs as the Role chosen for it and says what '
      'its Role does not allow', (tester) async {
    final kit = PageKit();
    final table = await showBudget(tester, kit);
    kit.fake.automations.add(
      BridgeWorkspaceAutomation(
        id: 'a1',
        setup: flagLarge(table),
        on_: true,
        owner: table,
        role: canEdit,
      ),
    );
    kit.fake.allowances[table] = {canView: nothing, canEdit: everything};
    await kit.workspace.apply(
      mutation(BridgeMutationKind.setAutomationOn, automation: 'a1', on: true),
    );
    await tap(tester, find.byKey(const Key('sidebar automations')));
    expect(find.text('Can edit'), findsOneWidget);
    await tap(tester, find.text('Flag large expenses'));
    expect(find.text('allows every step'), findsOneWidget);

    await tap(tester, find.byKey(const Key('token runs as')));
    await tap(tester, find.text('Can view').last);
    final assigned = kit.applied(BridgeMutationKind.setAutomationRole).single;
    expect((assigned.automation, assigned.role), ('a1', canView));
    expect(find.text('allows no Read on Expenses'), findsOneWidget);
  });

  testWidgets('Pages and Sources are Role targets, and a Source takes only '
      'Read', (tester) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await kit.fake.addSource(
      area: kit.fake.areas.single.id,
      path: '/Users/benni/bank-export.csv',
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    await tap(tester, find.byKey(const Key('token add grant')));
    expect(find.text(untitled), findsWidgets);
    await tap(tester, find.text('bank-export.csv').last);
    final grant = lastRole(kit).grants.single;
    expect((grant.kind, grant.allows.read), (BridgeTargetKind.source, true));
    for (final capability in ['Propose', 'Apply', 'Approve', 'Manage']) {
      expect(
        tester
            .widget<Checkbox>(find.byKey(Key('allow $capability 0')))
            .onChanged,
        isNull,
        reason: capability,
      );
    }
    expect(find.byTooltip('Sources are read-only'), findsNWidgets(4));
  });

  testWidgets('a Role names the sensitive changes that wait for an agent', (
    tester,
  ) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    await tap(tester, find.text('New Role'));
    expect(find.text('Sensitive changes'), findsOneWidget);
    expect(
      find.text('An agent’s sensitive change waits for your approval.'),
      findsOneWidget,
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

  testWidgets('the built-in agent takes a Role under Agents', (tester) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Roles'));
    expect(find.text('Agents'), findsWidgets);
    expect(find.text('Liquid AI'), findsOneWidget);
    await tap(tester, find.byKey(const Key('token agent role')).first);
    await tap(tester, find.text('Can view').last);
    final assigned = kit.applied(BridgeMutationKind.setAgentRole).single;
    expect(
      (assigned.agent, assigned.role),
      (kit.workspace.builtInAgent, canView),
    );
  });

  testWidgets(
    'other agents take a Role under Agents, as the built-in agent does',
    (tester) async {
      final kit = PageKit();
      await showBudget(tester, kit);
      await tap(tester, find.text('Settings'));
      await tap(tester, find.text('Roles'));
      expect(find.text('Other agents'), findsOneWidget);
      await tap(tester, find.byKey(const Key('token agent role')).last);
      await tap(tester, find.text('Can view').last);
      final assigned = kit.applied(BridgeMutationKind.setAgentRole).single;
      expect((assigned.agent, assigned.role), (otherAgents, canView));
    },
  );

  testWidgets('a Page is protected from its menu, which names what it keeps', (
    tester,
  ) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('protect page')));
    final protect = kit.applied(BridgeMutationKind.protectPage).single;
    expect(protect.page, kit.page);
    expect(protect.roles, isEmpty);
  });

  testWidgets('a Source is protected from its menu', (tester) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    await kit.fake.addSource(
      area: kit.fake.areas.single.id,
      path: '/Users/benni/bank-export.csv',
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('bank-export.csv').first);
    await tap(tester, find.byKey(const Key('source actions')));
    await tap(tester, find.byKey(const Key('protect source')));
    expect(
      kit.applied(BridgeMutationKind.protectSource).single.source,
      kit.fake.sourceList.values.single.single.id,
    );
  });

  testWidgets('History names the built-in agent for the person it acts for', (
    tester,
  ) async {
    final kit = PageKit();
    await showBudget(tester, kit);
    BridgeActor agent(String id) =>
        BridgeActor(kind: BridgeActorKind.agent, id: id, person: null);
    final scribe = HostAgent(address: null, agent: agentOf('Scribe'));
    expect(
      actorName(kit.workspace, agent(kit.workspace.builtInAgent), []),
      'Liquid AI for you',
    );
    expect(
      actorName(kit.workspace, agent('agent-Scribe'), [scribe]),
      'Scribe for you',
    );
    expect(
      actorName(kit.workspace, agent('agent-Gone'), [scribe]),
      'An agent for you',
    );
  });
}
