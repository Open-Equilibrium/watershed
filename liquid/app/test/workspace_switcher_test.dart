import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_workspace.dart';
import 'focus_kit.dart';

void main() {
  late Map<String, CoreWorkspace> opened;

  Future<Workspaces> show(WidgetTester tester, {bool failNew = false}) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    opened = {};
    final workspaces = await Workspaces.load('/workspaces', (path) async {
      if (failNew && !path.endsWith('/Workspace')) {
        return (
          state: null,
          problem: 'The Workspace did not open: no key',
          missing: null,
        );
      }
      final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new);
      if (core.bridge.isDisposed) core.reopen();
      final state = WorkspaceState(core.bridge);
      state.open.value = await state.start();
      return (state: state, problem: null, missing: null);
    });
    await tester.pumpWidget(
      LiquidApp(
        launch: ValueNotifier(Launch(SessionState(null), problem: null)),
        workspaces: workspaces,
      ),
    );
    await tester.pumpAndSettle();
    return workspaces;
  }

  Future<void> settle(WidgetTester tester) async {
    for (var turn = 0; turn < 20; turn++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 2)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await settle(tester);
  }

  testWidgets('the bottom edge of the workspace row opens its switcher', (
    tester,
  ) async {
    await show(tester);
    final row = tester.getRect(find.byKey(const Key('current workspace')));
    await tester.tapAt(Offset(row.center.dx, row.bottom - 1));
    await settle(tester);
    expectOne(find.byKey(const Key('workspace menu')));
  });

  testWidgets('＋ makes a Workspace to name; a click or ⌥⌘2 switches', (
    tester,
  ) async {
    final workspaces = await show(tester);
    await tap(tester, find.byKey(const Key('new workspace')));
    expect(workspaces.at, 1);
    expect(opened['Workspace']!.bridge.isDisposed, isTrue);
    expectOne(find.byKey(const Key('workspace menu')));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('workspace name')))
          .controller!
          .text,
      newWorkspaceName,
    );
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('workspace menu')));
    await tap(tester, find.byKey(const Key('workspace 0')));
    expect(workspaces.at, 0);
    expectNone(find.byKey(const Key('workspace menu')));
    await chord(tester, .meta, .digit1);
    expect(workspaces.at, 0, reason: '⌘1 stays the Chat\'s');
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyDownEvent(.alt);
    await tester.sendKeyEvent(.digit2);
    await tester.sendKeyUpEvent(.alt);
    await tester.sendKeyUpEvent(.meta);
    await settle(tester);
    expect(workspaces.at, 1);
  });
}
