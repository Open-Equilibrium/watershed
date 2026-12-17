import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';

import 'agent_review_test.dart' show announce, liquidAi;
import 'history_test.dart' show entry;
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  double fromHeader(WidgetTester tester, Finder finder) =>
      tester.getTopLeft(finder).dy -
      tester.getTopLeft(find.byKey(const Key('page-header'))).dy;

  testWidgets('under its title a Page says when and by whom it was last '
      'edited, and its first Block starts 120 px below the header top', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    final first = find.byKey(ValueKey(kit.fake.views[kit.page]![0].id));
    expect(find.textContaining('Edited'), findsNothing);
    expect(fromHeader(tester, first), 100);

    final today = DateTime.now();
    final at = DateTime(today.year, today.month, today.day, 9, 5);
    kit.fake.entries.add(
      BridgeEntry(
        actions: const ['e1'],
        at: at.millisecondsSinceEpoch,
        actor: liquidAi(kit),
        origin: BridgeOrigin.app,
        allowedBy: 'Can manage',
        title: 'Edited text',
        page: kit.page,
        undone: false,
        revertable: true,
        purged: false,
        toReview: false,
      ),
    );
    await announce(tester, kit);

    expect(
      find.text('Edited 09:05 by Tide', findRichText: true),
      findsOneWidget,
    );
    expect(tester.getSize(find.byKey(const Key('page-header'))).height, 44);
    expect(fromHeader(tester, find.byKey(const Key('page-title'))), 50);
    expect(fromHeader(tester, first), 120);

    kit.fake.entries.insert(0, entry('e2', 'Edited text', page: kit.page));
    await announce(tester, kit);
    expect(find.textContaining('by you', findRichText: true), findsOneWidget);
  });

  testWidgets('the Add icon button lays over the title row instead of adding '
      'height above it', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    final title = tester.getRect(find.byKey(const Key('page-title')));
    final add = tester.getRect(find.byKey(const Key('add page icon')));
    expect(add.top, greaterThanOrEqualTo(title.top));
    expect(add.bottom, lessThanOrEqualTo(title.bottom));
  });
}
