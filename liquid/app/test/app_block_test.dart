import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  testWidgets('an App Block renders in a View on another Page', (tester) async {
    final kit = PageKit();
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final app = kit.fake.apps.single.id;
    final area = kit.workspace.areas.value.single.id;
    final review = (await kit.workspace.apply(
      mutation(BridgeMutationKind.createPage, area: area, text: 'Review'),
    )).page!;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addAppView,
        page: review,
        block: app,
        text: 'Fitness overview',
      ),
    );

    kit.workspace.open.value = OpenPage(area, review);
    await tester.pumpAndSettle();

    expect(kit.fake.views[review]!.single.block, app);
    expect(find.text('Fitness overview'), findsOneWidget);
    expect(find.text('This App could not run.'), findsNothing);
  });

  testWidgets('Connections… binds a Table to an alias, and Remove unbinds it', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, [
      const TablePart([]),
      const AppPart(
        'Fitness overview',
        connections: [BridgeAppConnection(alias: 'workouts', table: null)],
      ),
    ]);
    final table = kit.fake.databases.keys.single;
    final view = kit.fake.views[kit.page]!.last;
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view.id))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(find.byKey(Key('handle ${view.id}'))));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('handle ${view.id}')));
    await tap(
      tester,
      find.descendant(
        of: find.byType(Menu),
        matching: find.text('Connections…'),
      ),
    );
    final dialog = find.byType(ActionDialog);
    expect(find.text('Connections'), findsOneWidget);
    expect(
      find.descendant(of: dialog, matching: find.text('Cancel')),
      findsNothing,
    );
    expect(
      find.descendant(of: dialog, matching: find.text('Done')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: dialog, matching: find.text('Not connected')),
      findsOneWidget,
    );

    await tap(tester, find.byKey(const Key('connect workouts')));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('Expenses')),
    );
    final bind = kit.applied(BridgeMutationKind.bindAppConnection).single;
    expect(
      (bind.block, bind.text, bind.table),
      (view.block, 'workouts', table),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: dialog, matching: find.text('Expenses')),
      findsOneWidget,
    );

    await tap(tester, find.byKey(const Key('disconnect workouts')));
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.unbindAppConnection), hasLength(1));
    expect(
      find.descendant(of: dialog, matching: find.text('Not connected')),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(dialog, findsNothing);
    await mouse.removePointer();
  });

  testWidgets('an App Block names the persistent agent that wrote its draft', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [
      AppPart(
        'Fitness overview',
        draft: const BridgeAppDraft(
          files: [BridgeAppFile(path: 'ui.tsx', text: 'New line\n')],
          check: 'built, 3 actions and 5 clicks passed on test data',
          author: BridgeActor(kind: BridgeActorKind.agent, id: 'agent-Scribe'),
          changes: [],
          connections: [],
        ),
      ),
    ]);
    final shell = tester.widget<AgentShell>(find.byType(AgentShell));
    shell.state!.agents.list.value = [
      HostAgent(address: null, agent: agentOf('Scribe')),
    ];
    await tester.pumpAndSettle();
    expect(find.textContaining('Draft by Scribe'), findsOneWidget);
  });
}
