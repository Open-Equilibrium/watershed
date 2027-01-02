import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart' show noticeFade;
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/pending_values.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'chat_kit.dart' show ChatBench, runIdleTasksAtOnce;
import 'fake_backend.dart';
import 'core_workspace.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

void main() {
  late Map<String, CoreWorkspace> opened;
  late Workspaces workspaces;

  Future<Workspaces> show(WidgetTester tester, [SessionState? session]) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    opened = {};
    workspaces = await Workspaces.load('/workspaces', (path, _) async {
      final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new);
      if (core.bridge.isDisposed) core.reopen();
      final state = WorkspaceState(core.bridge);
      state.open.value = await state.start();
      if (session != null) state.open.value = null;
      return (state: state, problem: null, unopened: null);
    });
    await tester.pumpWidget(
      LiquidApp(
        launch: ValueNotifier(
          Launch(session ?? SessionState(null), problem: null),
        ),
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

  testWidgets('a conflicting file keeps its Workspace open until discarded', (
    tester,
  ) async {
    runIdleTasksAtOnce(tester);
    final host = FakeAgentHost()..threadList = [threadOf('thread-1')];
    final state = SessionState(host);
    await state.loadStart();
    final spaces = await show(tester, state);
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    final editor = await ChatBench(tester, host, state).conflictingFile();
    unawaited(spaces.create('Second'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(spaces.at, 0);
    expect(codeIn(tester, editor).text, 'mine');
    unawaited(spaces.create('Second'));
    await tester.pumpAndSettle();
    await tap(tester, find.text(leaveUnsavedLabel));
    expect(spaces.at, 1);
    expect(host.session.files['a.dart'], 'outside');
  });

  testWidgets('probe a stale Leave action cannot switch another Workspace', (
    tester,
  ) async {
    final spaces = await show(tester);
    unawaited(spaces.create('Second'));
    await settle(tester);
    unawaited(spaces.create('Third'));
    await settle(tester);
    final state = spaces.current!;
    state.pendingValues.keep(
      UnsentText(draftAt('table'), 'pending text')
        ..refusal = 'The field is gone.',
    );
    await tap(tester, keyed('workspace 0'));
    expect(spaces.at, 2);
    await tap(tester, keyed('status open'));
    expect(spaces.at, 0);
    await tap(tester, keyed('workspace 1'));
    expect(spaces.at, 1);
    if (keyed('status open').evaluate().isNotEmpty) {
      expectText('Leave without saving');
      await tap(tester, keyed('status open'));
    }
    expect(spaces.at, 1);
  });

  testWidgets('probe deleted Page after switch leaves an empty Area', (
    tester,
  ) async {
    final spaces = await show(tester);
    final state = spaces.current!;
    final first = state.open.value!;
    final other = await state.createArea('Other');
    final id = newId();
    await state.apply(mutation(.createPage, area: other, id: id, text: 'Lost'));
    state.open.value = OpenPage(other, id);
    await tester.pumpAndSettle();
    state.open.value = first;
    await tester.pumpAndSettle();
    unawaited(spaces.create());
    await settle(tester);
    final former = opened['Workspace']!;
    former.reopen();
    await former.bridge.apply(mutation: mutation(.deletePage, page: id));
    await tap(tester, keyed('workspace 0'));
    expect(spaces.current!.open.value!.page, first.page);
    expect(
      spaces.current!.pages(other).value.any((page) => page.id == id),
      isFalse,
    );
    await chord(tester, .metaLeft, .bracketLeft);
    expect(spaces.current!.open.value?.page == id, isFalse);
  });

  testWidgets('returning to a Workspace keeps Back and Forward', (
    tester,
  ) async {
    final spaces = await show(tester);
    final state = spaces.current!;
    final first = state.open.value!;
    for (final name in ['Plan', 'Notes']) {
      final id = newId();
      await state.apply(
        mutation(.createPage, area: first.area, id: id, text: name),
      );
      state.open.value = OpenPage(first.area, id);
      await tester.pumpAndSettle();
    }
    await chord(tester, .metaLeft, .bracketLeft);
    final middle = state.open.value!;
    expect(state.titleOf(middle.page), 'Plan');
    unawaited(spaces.create());
    await settle(tester);
    await tap(tester, keyed('workspace 0'));
    expect(spaces.current!.open.value!.page, middle.page);
    await chord(tester, .metaLeft, .bracketRight);
    expect(spaces.current!.titleOf(spaces.current!.open.value!.page), 'Notes');
    await chord(tester, .metaLeft, .bracketLeft);
    await chord(tester, .metaLeft, .bracketLeft);
    expect(spaces.current!.open.value!.page, first.page);
  });

  testWidgets('Undo takes the offered action once, even in another Workspace', (
    tester,
  ) async {
    final spaces = await show(tester);
    final session = tester
        .widget<LiquidApp>(find.byType(LiquidApp))
        .launch
        .value
        .state;
    await spaces.current!.rename(spaces.current!.open.value!.page, 'Notes');
    await tester.pumpAndSettle();
    var restored = 0;
    void offer() => session.notify(
      .info,
      'Moved the Workspace to Trash',
      restoreWorkspace: true,
      undo: () => restored++,
    );
    unawaited(spaces.create().then((_) => offer()));
    await settle(tester);
    expect(spaces.at, 1);
    expectNone(find.text('Undo Ctrl+Z'));
    await chord(tester, .controlLeft, .keyZ);
    expect(restored, 0);
    await tap(tester, keyed('status undo'));
    expect(restored, 1);
    expectNone(keyed('status undo'));
    expect(session.notices.value, isEmpty);

    unawaited(spaces.switchTo(0).then((_) => offer()));
    await settle(tester);
    expect(spaces.at, 0);
    expectText('Undo Ctrl+Z');
    await chord(tester, .controlLeft, .keyZ);
    expect(restored, 2);
    expectNone(keyed('status undo'));
    expect(session.notices.value, isEmpty);

    offer();
    await tap(tester, keyed('workspace 1'));
    expect(spaces.at, 1);
    expectNone(find.text('Undo Ctrl+Z'));
    await chord(tester, .controlLeft, .keyZ);
    expect(restored, 2);
    await tester.pump(noticeFade);
    await answer(tester, 'Notice expiry', () => session.notice.value == null);
    await tester.pump();
    expectNone(keyed('status undo'));
  }, variant: const TargetPlatformVariant({TargetPlatform.linux}));

  testWidgets('＋ makes a Workspace to name; a click or ⌥⌘2 switches', (
    tester,
  ) async {
    final workspaces = await show(tester);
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
