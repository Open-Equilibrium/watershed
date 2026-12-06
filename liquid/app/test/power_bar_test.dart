import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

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

  testWidgets('⌘K opens the PowerBar over the Page; esc closes it', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
    await open(tester);
    expect(inBar('Recent'), findsOneWidget);
    expect(inBar('New Page'), findsOneWidget);
    expect(inBar('Arrange'), findsOneWidget);
    expect(inBar('Settings'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(bar(), findsNothing);
  });

  testWidgets('Automations opens the Automations dialog', (tester) async {
    await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
    await open(tester);
    await type(tester, '>Automations');
    expect(inBar('Automations'), findsOneWidget);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('automations')), findsOneWidget);
  });

  testWidgets('typing searches text and Pages; ⏎ opens the first', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
    final shared = await kit.workspace.apply(
      mutation(BridgeMutationKind.createArea, text: 'Shared'),
    );
    final trip = await kit.workspace.apply(
      mutation(BridgeMutationKind.createPage, area: shared.area, text: 'Trip'),
    );
    await tester.pumpAndSettle();
    await open(tester);
    await type(tester, 'tues');
    expect(inBar('Text'), findsOneWidget);
    expect(inBar('We expect rain on Tuesday.'), findsOneWidget);
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      'trip',
    );
    await tester.pump();
    expect(
      inBar('We expect rain on Tuesday.'),
      findsNothing,
      reason: 'hits of an earlier query are gone at once',
    );
    await type(tester, 'trip');
    expect(inBar('Pages'), findsOneWidget);
    expect(inBar('Shared'), findsOneWidget, reason: 'the hit’s own area');
    await enter(tester);
    expect(bar(), findsNothing);
    expect(kit.workspace.open.value?.page, trip.page);
    expect(kit.fake.device['recent'], contains(trip.page));
  });

  testWidgets('an opened Table is not a recent Page', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final area = kit.workspace.open.value!.area;
    for (final title in ['Two', 'Three']) {
      final page = await kit.workspace.apply(
        mutation(BridgeMutationKind.createPage, area: area, text: title),
      );
      kit.workspace.open.value = OpenPage(area, page.page!);
      await tester.pumpAndSettle();
    }
    final table = kit.fake.tables.single.id;
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    expect(kit.workspace.recent.value, isNot(contains(table)));
    await open(tester);
    for (final title in ['Three', 'Two', 'Untitled']) {
      expect(inBar(title), findsOneWidget, reason: title);
    }
  });

  testWidgets('a text hit opens its Page with the caret in that Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan')]);
    final area = kit.workspace.open.value!.area;
    final trip = (await kit.workspace.apply(
      mutation(BridgeMutationKind.createPage, area: area, text: 'Trip'),
    )).page!;
    await kit.workspace.apply(
      mutation(BridgeMutationKind.addSection, page: trip, text: 'Intro'),
    );
    final found = await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addSection,
        page: trip,
        after: kit.fake.views[trip]!.first.id,
        text: 'Book the flat in Alfama',
      ),
    );
    await open(tester);
    await type(tester, 'alfa');
    await enter(tester);
    expect(kit.workspace.open.value?.page, trip);
    final focused = tester
        .stateList<SectionEditorState>(find.byType(SectionEditor))
        .where((editor) => editor.focus.hasFocus);
    expect(focused.single.model.paras.single.text, 'Book the flat in Alfama');
    expect(found.view, isNotNull);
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

  testWidgets('/table opens the Table picker, and ⏎ there makes a Table', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '/table');
    expect(inBar('Existing Table…'), findsNothing);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('table picker')), findsOneWidget);
    await enter(tester);
    expect(kit.applied(BridgeMutationKind.addDatabaseBlock), hasLength(1));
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

  testWidgets('a Block goes after the last View once the focused one left', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan'), const TextPart('Gone')]);
    final views = kit.fake.views[kit.page]!;
    final gone = views.last.id;
    await tester.tap(sectionText('Gone'));
    await tester.pumpAndSettle();
    await kit.workspace.apply(
      mutation(BridgeMutationKind.removeView, page: kit.page, view: gone),
    );
    await tester.pumpAndSettle();
    await open(tester);
    await type(tester, '/white');
    await enter(tester);
    final added = kit.applied(BridgeMutationKind.addWhiteboardBlock).single;
    expect(added.after, views.first.id);
  });

  testWidgets('> lists actions; Arrange turns on Arrange mode', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '>');
    expect(inBar('Only actions your Role allows'), findsOneWidget);
    await type(tester, '>arr');
    await enter(tester);
    expect(find.byKey(const Key('arrange bar')), findsOneWidget);
  });

  testWidgets('> History and > Page history open them', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '>page hist');
    await enter(tester);
    expect(kit.workspace.pageHistory.value, kit.page);
    kit.workspace.pageHistory.value = null;
    await tester.pumpAndSettle();
    await open(tester);
    await type(tester, '>history');
    await enter(tester);
    expect(kit.workspace.history.value?.block, isNull);
    expect(find.byKey(const Key('history')), findsOneWidget);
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

  testWidgets(
    'a search still waiting shows Loading… after a short delay, then its results',
    (tester) async {
      await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
      await open(tester);
      kit.fake.deferredKinds = {BridgeQueryKind.search};
      kit.fake.deferred = [];
      await tester.enterText(
        find.descendant(of: bar(), matching: find.byType(TextField)),
        'rain',
      );
      await tester.pump();
      expectNone(inBar('Loading…'));
      await tester.pump(WsMetrics.motionPanel);
      expectOne(inBar('Loading…'));
      for (final release in [...kit.fake.deferred!]) {
        release.complete();
      }
      kit.fake.deferredKinds = {};
      await tester.pumpAndSettle();
      expectNone(inBar('Loading…'));
    },
  );

  testWidgets('an Enter that commits an IME candidate runs no command', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '/white');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '/white',
        selection: TextSelection.collapsed(offset: 6),
        composing: TextRange(start: 1, end: 6),
      ),
    );
    await enter(tester);
    expect(bar(), findsOneWidget, reason: 'the composition is still open');
    expect(kit.applied(BridgeMutationKind.addWhiteboardBlock), isEmpty);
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
  testWidgets('a Table in the results shows its icon', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.tables.single.id;
    await kit.workspace.apply(
      mutation(BridgeMutationKind.setTableIcon, block: table, text: '💰'),
    );
    await open(tester);
    await type(tester, 'Expen');
    expect(
      find.descendant(of: bar(), matching: find.text('💰')),
      findsOneWidget,
    );
  });
}
