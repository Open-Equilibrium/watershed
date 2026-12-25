import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_workspace.dart';
import 'focus_kit.dart';
import 'shared_state.dart';

void main() {
  testWidgets('the open Workspace puts the Capabilities hammer on the rail', (
    tester,
  ) async {
    await sizeWindow(tester, const Size(1400, 900));
    final workspaces = await Workspaces.load('/workspaces', (path) async {
      final state = WorkspaceState(CoreWorkspace().bridge);
      state.open.value = await state.start();
      return (state: state, problem: null, unopened: null);
    });
    await pumpLiquid(
      tester,
      LiquidApp(
        launch: ValueNotifier(Launch(SessionState(null), problem: null)),
        workspaces: workspaces,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Capabilities'), findsOneWidget);
  });
}
