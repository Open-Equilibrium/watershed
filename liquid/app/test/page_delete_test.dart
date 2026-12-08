import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';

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
