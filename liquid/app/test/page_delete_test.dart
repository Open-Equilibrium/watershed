import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> show(WidgetTester tester) =>
      kit.show(tester, const [], fresh: true);

  String area() => kit.core.areas.single.id;

  List<String> titles() => [
    for (final page in kit.core.pagesOf(area())) page.title,
  ];

  Finder inSidebar(String text) =>
      inside(find.byType(Sidebar), find.text(text));

  Future<void> rowMenu(WidgetTester tester, String row, String action) async {
    await tester.tapAt(
      tester.getCenter(inSidebar(row).first),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text(action).last);
  }

  Future<void> named(WidgetTester tester, String title) async {
    await kit.workspace.rename(kit.page, title);
    await tester.pumpAndSettle();
  }

  testWidgets(
    'Trash finds a subpage and restores the whole branch by keyboard',
    (tester) async {
      await show(tester);
      await named(tester, 'Trip');
      for (var at = 0; at < 2; at++) {
        await kit.workspace.apply(
          mutation(
            .createPage,
            area: area(),
            parent: kit.page,
            text: 'Packing $at',
          ),
        );
      }
      await tester.pumpAndSettle();

      await rowMenu(tester, 'Trip', 'Move to Trash');
      expect(titles(), isEmpty);
      await tap(tester, find.byTooltip('Trash'));
      expect(find.text('Trip', findRichText: true), findsAtLeastNWidgets(2));
      await tester.enterText(
        find.bySemanticsLabel('Search Trash'),
        'Packing 1',
      );
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expectOne(find.bySemanticsLabel('Restore'));
      await tap(tester, find.text('Delete for good…'));
      await key(tester, .enter);
      expectNone(find.text('Delete for good'));
      await tap(tester, find.text('Restore'));
      expect(titles(), ['Trip', 'Packing 0', 'Packing 1']);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(titles(), isEmpty);
    },
  );

  testWidgets('a Page without subpages is deleted at once', (tester) async {
    await show(tester);
    await named(tester, 'Trip');
    await rowMenu(tester, 'Trip', 'Move to Trash');
    expect(titles(), isEmpty);
    expectOne(keyed('status undo'));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(keyed('status undo'));
    expect(titles(), ['Trip']);
  });
}
