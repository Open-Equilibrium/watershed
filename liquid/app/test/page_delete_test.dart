import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Future<void> show(WidgetTester tester) =>
      kit.show(tester, const [], fresh: true);

  String area() => kit.fake.areas.single.id;

  List<String> titles() => [
    for (final page in kit.fake.pages[area()]!) page.title,
  ];

  Finder inSidebar(String text) =>
      find.descendant(of: find.byType(Sidebar), matching: find.text(text));

  Future<void> rowMenu(WidgetTester tester, String row, String action) async {
    await tester.tapAt(
      tester.getCenter(inSidebar(row).first),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text(action).last);
    await tester.pumpAndSettle();
  }

  Future<void> named(WidgetTester tester, String title) async {
    await kit.workspace.rename(kit.page, title);
    await tester.pumpAndSettle();
  }

  testWidgets('a Page row deletes a Page without subpages at once, and the '
      'notice’s Undo offers to take it back', (tester) async {
    await show(tester);
    await named(tester, 'Trip');
    await kit.workspace.newPage(area(), show: false);
    await tester.pumpAndSettle();

    await rowMenu(tester, 'Trip', 'Delete');
    expect(titles(), ['']);
    expect(find.text('Delete Page'), findsNothing);
    expect(find.text('Deleted the Page “Trip”'), findsOneWidget);

    await tester.tap(find.byKey(const Key('status undo')));
    await tester.pumpAndSettle();
    expect(kit.fake.undos, 1);
  });

  testWidgets('a Page with subpages asks first, naming them, and Cancel keeps '
      'the tree', (tester) async {
    await show(tester);
    await named(tester, 'Trip');
    await kit.workspace.newPage(area(), parent: kit.page, show: false);
    await kit.workspace.newPage(area(), parent: kit.page, show: false);
    await tester.pumpAndSettle();

    await rowMenu(tester, 'Trip', 'Delete');
    expect(
      find.text('Its 2 subpages go with it. Undo brings them back.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(titles(), ['Trip', '', '']);

    await rowMenu(tester, 'Trip', 'Delete');
    await tester.tap(find.text('Delete Page'));
    await tester.pumpAndSettle();
    expect(titles(), isEmpty);
  });

  testWidgets(
    'deleting the open Page opens the Page above it in the Explorer',
    (tester) async {
      await show(tester);
      await named(tester, 'Budget');
      await kit.workspace.newPage(area(), show: false);
      final trip = kit.fake.pages[area()]!.last.id;
      await tester.pumpAndSettle();
      await kit.workspace.rename(trip, 'Trip');
      await tester.pumpAndSettle();
      kit.workspace.open.value = OpenPage(area(), trip);
      await tester.pumpAndSettle();

      await rowMenu(tester, 'Trip', 'Delete');
      expect(kit.workspace.open.value?.page, kit.page);
      expect(titles(), ['Budget']);
    },
  );

  testWidgets('the Page menu deletes the open Page after its divider', (
    tester,
  ) async {
    await show(tester);
    await named(tester, 'Trip');
    await tester.tap(find.byKey(const Key('page menu')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('delete page')));
    await tester.pumpAndSettle();
    expect(titles(), isEmpty);
    expect(kit.workspace.open.value, isNull);
  });
}
