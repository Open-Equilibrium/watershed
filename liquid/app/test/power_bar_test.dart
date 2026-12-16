import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  Finder bar() => find.byKey(const Key('power bar'));

  Finder inBar(String text) =>
      find.descendant(of: bar(), matching: find.text(text));

  Future<void> open(WidgetTester tester) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(bar(), findsOneWidget);
  }

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      text,
    );
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  Future<void> enter(WidgetTester tester) async {
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
  }

  testWidgets('a thread is found by its title under Threads, and ⏎ opens it', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login'),
        threadOf('two', title: 'Add tests'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await kit.show(tester, const [], session: state);
    await open(tester);
    await type(tester, 'log');
    expect(inBar('Threads'), findsOneWidget);
    expect(inBar('Fix login'), findsOneWidget);
    expect(inBar('Add tests'), findsNothing);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(host.calls, contains('open one'));
  });

  testWidgets('a thread found in the PowerBar shows the Chat over an open '
      'Page', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('one', title: 'Fix login')];
    final state = SessionState(host);
    await state.loadStart();
    final workspace = WorkspaceState(FakeWorkspace());
    addTearDown(workspace.dispose);
    workspace.open.value = await workspace.start(show: true);
    await pumpApp(tester, AgentShell(state: state, workspace: workspace));
    expect(workspace.open.value, isNotNull);
    await open(tester);
    await type(tester, 'login');
    await enter(tester);
    expect(bar(), findsNothing);
    expect(workspace.open.value, isNull);
  });

  Future<void> releaseReads(WidgetTester tester) async {
    for (var round = 0; round < 4; round++) {
      await tester.pump();
      for (final read in [...kit.fake.deferred!]) {
        if (!read.isCompleted) read.complete();
      }
    }
    await tester.pumpAndSettle();
  }

  testWidgets('Automations opens the Automations dialog', (tester) async {
    await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
    await open(tester);
    await type(tester, '>Automations');
    expect(inBar('Automations'), findsOneWidget);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('automations')), findsOneWidget);
  });

  testWidgets(
    'a Table row is found as a Row in its Table; ⏎ opens the Table on it',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.fake.tables.single.id;
      await open(tester);
      await type(tester, 'electric');
      expect(inBar('Row in Expenses'), findsOneWidget);
      await enter(tester);
      expect(bar(), findsNothing);
      expect(kit.workspace.open.value?.table, table);
      expect(kit.workspace.open.value?.row, 'r2');
    },
  );

  testWidgets(
    'a Media Block’s file name is found; ⏎ opens its Page with the Block selected',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        const MediaPart('Rental agreement.pdf', [1, 2, 3]),
      ]);
      final page = kit.workspace.open.value!.page;
      final media = kit.fake.views[page]!.singleWhere(
        (view) => view.kind == BridgeBlockKind.media,
      );
      await open(tester);
      await type(tester, 'rental');
      expect(inBar('Media'), findsOneWidget);
      expect(inBar('Rental agreement.pdf'), findsOneWidget);
      await enter(tester);
      expect(bar(), findsNothing);
      expect(kit.workspace.open.value?.page, page);
      expect(kit.workspace.currentPage.value?.selected.value, media.id);
    },
  );

  testWidgets('/ lists the Blocks, and ⏎ adds one to the Page', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '/');
    expect(
      find.descendant(of: bar(), matching: find.textContaining('Add to ')),
      findsOneWidget,
      reason: 'one heading over all the new Blocks',
    );
    await type(tester, '/white');
    expect(inBar('Whiteboard'), findsOneWidget);
    expect(inBar('Text'), findsNothing);
    await enter(tester);
    final added = kit.applied(BridgeMutationKind.addWhiteboardBlock).single;
    expect(
      (added.page, added.after),
      (kit.page, kit.fake.views[kit.page]!.first.id),
    );
  });

  testWidgets('/app in the PowerBar opens the App picker, and ⏎ adds the App', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const AppPart('Fitness overview'),
    ]);
    await open(tester);
    await type(tester, '/app');
    await enter(tester);
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('app picker')), findsOneWidget);
    await enter(tester);
    final added = kit.applied(BridgeMutationKind.addAppView).single;
    expect((added.page, added.block), (kit.page, kit.fake.apps.single.id));
  });

  testWidgets('a tap of the Liquid key opens it, and the sidebar does too', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenses),
    ], shortcuts: ShortcutController.memory(ShortcutSettings.liquidKey()));
    expect(find.text('⇪K'), findsOneWidget, reason: 'the hint follows keys');
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape, platform: 'macos');
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyEvent(LogicalKeyboardKey.keyL, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'the Liquid key held with another');
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.pump(const Duration(seconds: 1));
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'a hold shows the shortcuts instead');
    await tester.tap(find.text('Search or run a command'));
    await tester.pumpAndSettle();
    expect(bar(), findsOneWidget);
    await type(tester, '/table');
    await enter(tester);
    expect(find.byType(Dialog), findsOneWidget);
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'a dialog keeps the keys');
  });

  testWidgets('a text hit far down a long Page is scrolled to and focused', (
    tester,
  ) async {
    await kit.show(tester, [
      for (var line = 0; line < 80; line++) TextPart('line $line'),
      const TextPart('Book the flat in Alfama'),
    ]);
    await open(tester);
    await type(tester, 'alfa');
    await enter(tester);
    final focused = tester
        .stateList<SectionEditorState>(find.byType(SectionEditor))
        .where((editor) => editor.focus.hasFocus);
    expect(focused.single.model.paras.single.text, 'Book the flat in Alfama');
  });

  testWidgets(
    'a click on the Page title while a text hit is still opening its Page cancels the hit',
    (tester) async {
      await kit.show(tester, const [TextPart('Plans')]);
      final area = kit.workspace.open.value!.area;
      await kit.workspace.newPage(area, show: false);
      await kit.workspace.readPages(area);
      final other = kit.workspace
          .pages(area)
          .value
          .firstWhere((page) => page.id != kit.page);
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.addSection,
          page: other.id,
          text: 'Book the flat in Alfama',
        ),
      );
      kit.fake.deferredKinds = {BridgeQueryKind.views};
      kit.fake.deferred = [];
      await open(tester);
      await type(tester, 'alfa');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pump();
      for (final release in [...kit.fake.deferred!]) {
        release.complete();
      }
      await tester.pumpAndSettle();
      expect(
        tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .where((editor) => editor.focus.hasFocus),
        isEmpty,
      );
    },
  );

  testWidgets(
    'choosing the open Page from Recent with ⏎ cancels a text hit still opening it',
    (tester) async {
      await kit.show(tester, const [TextPart('Plans')]);
      final area = kit.workspace.open.value!.area;
      await kit.workspace.newPage(area, show: false);
      await kit.workspace.readPages(area);
      final other = kit.workspace
          .pages(area)
          .value
          .firstWhere((page) => page.id != kit.page);
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.addSection,
          page: other.id,
          text: 'Book the flat in Alfama',
        ),
      );
      kit.fake.deferredKinds = {BridgeQueryKind.views};
      kit.fake.deferred = [];
      await open(tester);
      await type(tester, 'alfa');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(kit.workspace.open.value?.page, other.id);
      await releaseReads(tester);
      expect(
        tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .where((editor) => editor.focus.hasFocus),
        isEmpty,
      );
    },
  );

  testWidgets(
    'a click on the name of a Table opened by a row hit keeps the focus while its rows load',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      kit.fake.deferredKinds = {BridgeQueryKind.rows};
      kit.fake.deferred = [];
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      await tester.tap(find.byKey(const Key('table page name')));
      kit.workspace.personInput();
      await tester.pump();
      await releaseReads(tester);
      expect(
        tester
            .widget<TextField>(find.byKey(const Key('table page name')))
            .focusNode!
            .hasFocus,
        isTrue,
      );
    },
  );

  testWidgets(
    'a row hit chosen again while its Table loads its rows looks the row up again',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      kit.fake.deferredKinds = {BridgeQueryKind.rows};
      kit.fake.deferred = [];
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      await releaseReads(tester);
      final electricity = tester.widget<DecoratedBox>(
        find
            .descendant(
              of: find.byKey(const ValueKey('cell r2 name')),
              matching: find.byType(DecoratedBox),
            )
            .first,
      );
      expect(electricity.decoration, isA<BoxDecoration>());
      expect(
        ((electricity.decoration as BoxDecoration).border as Border?)
            ?.top
            .width,
        2,
        reason: 'the row the hit names is the selected cell',
      );
    },
  );

  testWidgets(
    'a row hit chosen again on an open Table selects its first cell without opening the editor',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      expect(find.byKey(const Key('cell editor')), findsNothing);
    },
  );

  testWidgets('a pointer-down inside a dialog cancels a pending navigation', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plans')]);
    final request = kit.workspace.beginNavigation();
    unawaited(
      showDialog<void>(
        context: tester.element(find.byType(AgentShell)),
        builder: (_) => const Center(child: Text('Dialog body')),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Dialog body'));
    expect(kit.workspace.navigationIsCurrent(request), isFalse);
  });

  testWidgets('the window becoming inactive cancels a pending navigation', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plans')]);
    final request = kit.workspace.beginNavigation();
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    expect(kit.workspace.navigationIsCurrent(request), isFalse);
  });
}
