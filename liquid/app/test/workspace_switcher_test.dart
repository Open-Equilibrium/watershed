import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_workspace.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

void main() {
  late Map<String, CoreWorkspace> opened;
  late Workspaces workspaces;

  Future<Workspaces> show(WidgetTester tester) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    opened = {};
    workspaces = await Workspaces.load('/workspaces', (path) async {
      final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new);
      if (core.bridge.isDisposed) core.reopen();
      final state = WorkspaceState(core.bridge);
      state.open.value = await state.start();
      return (state: state, problem: null, unopened: null);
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
    var switched = false;
    unawaited(workspaces.switchTo(-1).whenComplete(() => switched = true));
    await answer(tester, 'The end of the switches', () => switched);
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
    expectOne(find.byTooltip('Capabilities'));
    await tap(tester, find.byKey(const Key('new workspace')));
    await key(tester, .escape);
    expect(opened, hasLength(1));
    await tap(tester, find.byKey(const Key('new workspace')));
    await tester.enterText(
      inside(find.byType(Dialog), find.byType(TextField)),
      'Writing',
    );
    await pressDone(tester);
    await settle(tester);
    expect(workspaces.at, 1);
    expect(workspaces.entries.last.name, 'Writing');
    expect(opened['Workspace']!.bridge.isDisposed, isTrue);
    expectNone(find.byKey(const Key('workspace menu')));
    await tap(tester, find.byKey(const Key('workspace 0')));
    expect(workspaces.at, 0);
    expectNone(find.byKey(const Key('workspace menu')));
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyDownEvent(.alt);
    await tester.sendKeyEvent(.digit2);
    await tester.sendKeyUpEvent(.alt);
    await tester.sendKeyUpEvent(.meta);
    await settle(tester);
    expect(workspaces.at, 1);
    await chord(tester, .meta, .digit1);
    await settle(tester);
    expect(workspaces.at, 1, reason: '⌘1 stays the Chat\'s');
  });
}
