import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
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

  testWidgets('a Page with subpages asks first, naming them, and Cancel keeps '
      'the tree', (tester) async {
    await show(tester);
    await named(tester, 'Trip');
    for (var at = 0; at < 2; at++) {
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.createPage,
          area: area(),
          parent: kit.page,
          text: '',
        ),
      );
    }
    await tester.pumpAndSettle();

    await rowMenu(tester, 'Trip', 'Delete');
    expectOne(find.text('Its 2 subpages go with it. Undo brings them back.'));
    await tap(tester, find.text('Cancel'));
    expect(titles(), ['Trip', '', '']);

    await rowMenu(tester, 'Trip', 'Delete');
    await tap(tester, find.text('Delete Page'));
    expect(titles(), isEmpty);
  });

  testWidgets('the Page menu deletes the open Page after its divider', (
    tester,
  ) async {
    await show(tester);
    await named(tester, 'Trip');
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('delete page')));
    expect(titles(), isEmpty);
    expect(kit.workspace.open.value, isNull);
  });
}
