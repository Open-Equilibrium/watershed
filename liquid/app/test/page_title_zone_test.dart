import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/icons.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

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

  testWidgets('a Table cell edit updates the Edited line once the write '
      'settles', (tester) async {
    await kit.show(tester, [const TextPart('Groceries'), TablePart(expenses)]);
    expect(kit.core.called('last_edit'), isNotEmpty);
    agentEdits(90);
    await settle(tester);
    expectOne(edited('Tide'));
    final paid = ValueKey('cell ${kit.id('r2')} ${kit.id('paid')}');
    await tap(tester, kit.inTable(find.byKey(paid)));
    await key(tester, .space);
    await settle(tester);
    expectOne(edited('you'));
    agentEdits(91);
    await settle(tester);
    kit.change(mutation(.renamePage, page: kit.page, text: 'October'));
    await settle(tester);
    expectOne(edited('you'));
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
