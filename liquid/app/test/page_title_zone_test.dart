import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/page_edited.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  double fromHeader(WidgetTester tester, Finder finder) =>
      tester.getTopLeft(finder).dy -
      tester.getTopLeft(find.byKey(const Key('page-header'))).dy;

  Finder edited(String by) =>
      find.textContaining(RegExp('^Edited .* by $by\$'), findRichText: true);

  Future<void> settle(WidgetTester tester) async {
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
  }

  void agentEdits(double amount) => kit.core
    ..allowAgent()
    ..agent('row set', {
      'table': kit.core.tables.single.id,
      'rows': [kit.id(expenses.first.id)],
      'set': ['Amount=$amount'],
    });

  testWidgets('under its title a Page says when and by whom it was last '
      'edited, and its first Block starts 148 px below the header top', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Groceries'),
      TablePart(expenses),
    ], before: () => kit.core.holds['last_edit'] = Completer<void>());
    final first = find.byKey(ValueKey(kit.views.first.id));
    expectNone(find.textContaining('Edited', findRichText: true));
    expect(fromHeader(tester, first), 148);

    kit.core.holds.remove('last_edit')!.complete();
    await settle(tester);
    expectOne(edited('you'));
    expect(tester.getSize(find.byKey(const Key('page-header'))).height, 44);
    expect(fromHeader(tester, find.byKey(const Key('page-title'))), 78);
    expect(fromHeader(tester, first), 148);

    agentEdits(90);
    await settle(tester);

    final at = kit.core.entries(page: kit.page).first.at.toInt();
    expectOne(edited('Tide'));
    expectOne(
      find.text('Edited ${editedWhen(at)} by Tide', findRichText: true),
    );
  });

  testWidgets('a Table cell edit updates the Edited line once the write '
      'settles', (tester) async {
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    agentEdits(90);
    await settle(tester);
    expectOne(edited('Tide'));
    final paid = ValueKey('cell ${kit.id('r2')} ${kit.id('paid')}');
    await tap(tester, kit.inTable(find.byKey(paid)));
    await key(tester, .space);
    await settle(tester);
    expectOne(edited('you'));
  });

  testWidgets('a Block change and a rename each update the Edited line once '
      'the writes settle', (tester) async {
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    for (final (amount, change) in [
      (90.0, mutation(.addSection, page: kit.page, text: 'Milk')),
      (91.0, mutation(.renamePage, page: kit.page, text: 'October')),
    ]) {
      agentEdits(amount);
      await settle(tester);
      expectOne(edited('Tide'));
      kit.change(change);
      await settle(tester);
      expectOne(edited('you'));
    }
  });

  testWidgets('opening a Page reads its last edit at once, without waiting '
      'for writes to settle, and no History', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    expect(kit.core.called('last_edit'), hasLength(1));
    expect(kit.core.called('history'), isEmpty);
  });

  testWidgets(
    'a burst of writes to the Page reads its last edit once, after the '
    'burst settles',
    (tester) async {
      await kit.show(tester, const [TextPart('Groceries')]);
      final before = kit.core.called('last_edit').length;
      for (var write = 0; write < 5; write++) {
        kit.change(mutation(.addSection, page: kit.page, text: 'Item $write'));
      }
      await tester.pump(const Duration(milliseconds: 500));
      expect(kit.core.called('last_edit').length, before);
      await tester.pump(const Duration(seconds: 1));
      expect(kit.core.called('last_edit').length, before + 1);
    },
  );

  testWidgets('Add icon sits above the title with a neutral glyph, shows on '
      'hover, and the title does not move', (tester) async {
    await kit.show(tester, const [TextPart('Groceries')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await typeIn(tester, 'Groceries');
    await tester.pumpAndSettle();
    final title = tester.getRect(find.byKey(const Key('page-title')));
    final add = find.byKey(const Key('add page icon'));
    expect(tester.getRect(add).bottom, lessThanOrEqualTo(title.top));
    expect(
      tester.widget<Icon>(inside(add, find.byType(Icon))).icon,
      isNot(LucideIcons.sparkles),
    );
    double shown() => tester
        .widget<AnimatedOpacity>(
          find.ancestor(of: add, matching: find.byType(AnimatedOpacity)).first,
        )
        .opacity;
    expect(shown(), 0);
    final gesture = await tester.createGesture(kind: .mouse);
    await gesture.addPointer(location: .zero);
    addTearDown(gesture.removePointer);
    await gesture.moveTo(tester.getCenter(find.byKey(const Key('page-title'))));
    await tester.pumpAndSettle();
    expect(shown(), 1);
    expect(tester.getRect(find.byKey(const Key('page-title'))), title);
  });
}
