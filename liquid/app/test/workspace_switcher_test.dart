import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/missing_workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'fake_workspace.dart';

void main() {
  late Map<String, FakeWorkspace> opened;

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
      final fake = opened.putIfAbsent(path.split('/').last, FakeWorkspace.new);
      fake.isDisposed = false;
      final state = WorkspaceState(fake);
      await state.start();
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

  testWidgets('＋ makes a Workspace to name; a click or ⌥⌘2 switches', (
    tester,
  ) async {
    final workspaces = await show(tester);
    await tap(tester, find.byKey(const Key('new workspace')));
    expect(workspaces.at, 1);
    expect(opened['Workspace']!.isDisposed, isTrue);
    expect(find.byKey(const Key('workspace menu')), findsOneWidget);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('workspace name')))
          .controller!
          .text,
      newWorkspaceName,
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('workspace menu')), findsNothing);
    await tap(tester, find.byKey(const Key('workspace 0')));
    expect(workspaces.at, 0);
    expect(find.byKey(const Key('workspace menu')), findsNothing);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.digit1);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pumpAndSettle();
    expect(workspaces.at, 0, reason: '⌘1 stays the Chat\'s');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.alt);
    await tester.sendKeyEvent(LogicalKeyboardKey.digit2);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.alt);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await settle(tester);
    expect(workspaces.at, 1);
  });

  testWidgets('a Workspace cell is named without its ⌥⌘ number, which shows '
      'only while the reveal key is held', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('new workspace')));
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    final cell = find.ancestor(
      of: find.byKey(const Key('workspace 0')),
      matching: find.byType(Tooltip),
    );
    expect(tester.widget<Tooltip>(cell).message, isNot(contains('⌥⌘')));
  });

  testWidgets(
    'switching keeps the Workspaces in list order and names the open one',
    (tester) async {
      final workspaces = await show(tester);
      for (var added = 0; added < 2; added++) {
        await tap(tester, find.byKey(const Key('new workspace')));
        await tester.testTextInput.receiveAction(TextInputAction.done);
        await tester.pumpAndSettle();
      }
      final pill = find.byKey(const Key('current workspace'));
      List<int> order() {
        double left(int index) => tester
            .getTopLeft(
              index == workspaces.at
                  ? pill
                  : find.byKey(Key('workspace $index')),
            )
            .dx;
        return [for (var index = 0; index < 3; index++) index]
          ..sort((a, b) => left(a).compareTo(left(b)));
      }

      expect(order(), [0, 1, 2]);
      await tap(tester, find.byKey(const Key('workspace 0')));
      expect(order(), [0, 1, 2]);
      expect(
        find.descendant(of: pill, matching: find.text('Workspace')),
        findsOneWidget,
      );
      await tap(tester, find.byKey(const Key('workspace 1')));
      expect(order(), [0, 1, 2]);
      expect(
        find.descendant(of: pill, matching: find.text(newWorkspaceName)),
        findsOneWidget,
      );
    },
  );
  testWidgets(
    'a Workspace whose file is missing shows its screen in the content',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 900));
      final workspaces = await Workspaces.load(
        '/workspaces',
        (path) async =>
            (state: null, problem: null, missing: '$path/replica.db'),
      );
      await tester.pumpWidget(
        LiquidApp(
          launch: ValueNotifier(Launch(SessionState(null), problem: null)),
          workspaces: workspaces,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MissingWorkspace), findsOneWidget);
      expect(find.text('/workspaces/Workspace/replica.db'), findsOneWidget);
    },
  );
}
