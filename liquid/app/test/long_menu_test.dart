import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

Widget _own(List<MenuEntry> entries) => Scaffold(
  body: Align(
    alignment: .topLeft,
    child: Menu(width: 240, entries: entries),
  ),
);

List<MenuEntry> _rows(int count, [ValueChanged<int>? onTap]) => [
  for (var index = 0; index < count; index++)
    MenuRow(label: 'Entry $index', onTap: () => onTap?.call(index)),
];

bool _lit(WidgetTester tester, String label) => find
    .ancestor(of: find.text(label), matching: find.byType(Container))
    .evaluate()
    .map((element) => (element.widget as Container).decoration)
    .whereType<BoxDecoration>()
    .any((look) => look.color == WsPalette.light.glassHighlight);

bool _inView(WidgetTester tester, String label) {
  final menu = tester.getRect(find.byType(Menu));
  final row = tester.getRect(find.text(label));
  return row.top >= menu.top && row.bottom <= menu.bottom;
}

void _window(WidgetTester tester, double height) {
  tester.view
    ..physicalSize = Size(800, height)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

void main() {
  testWidgets('typing a prefix marks the first matching menu action', (
    tester,
  ) async {
    final taken = <String>[];
    await pumpApp(
      tester,
      _own([
        for (final name in [
          'Customers',
          'Other',
          'Oranges',
          'Orders',
          'Orders archive',
        ])
          MenuRow(label: name, onTap: () => taken.add(name)),
      ]),
    );
    await key(tester, .arrowDown);
    await tester.sendKeyEvent(.keyO, character: 'o');
    await tester.sendKeyEvent(.keyR, character: 'r');
    await tester.sendKeyEvent(.keyD, character: 'd');
    await key(tester, .enter);
    expect(taken, ['Orders']);
  });

  testWidgets('caret suggestions fit a window narrower than the menu', (
    tester,
  ) async {
    const window = Size(260, 200);
    const menu = SizedBox(width: 340, height: 300);
    const caret = Rect.fromLTWH(250, 170, 2, 20);
    final overlay = Stack(children: [caretMenu(caret, window, 340, 300, menu)]);
    await tester.pumpWidget(
      Directionality(textDirection: .ltr, child: overlay),
    );
    expect(
      tester.getRect(find.byWidget(menu)).right,
      lessThanOrEqualTo(window.width),
    );
  });

  testWidgets('only moving the pointer takes over a menu', (tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(50, 48));
    addTearDown(mouse.removePointer);
    final taken = <int>[];
    await pumpApp(tester, _own(_rows(4, taken.add)));
    await key(tester, .arrowDown);
    await key(tester, .enter);
    await mouse.moveTo(tester.getCenter(find.text('Entry 1')));
    await key(tester, .enter);
    expect(taken, [0, 1]);
  });

  for (final count in [30, 500]) {
    group('a menu of $count entries', () {
      testWidgets('takes ↑, ↓, Home, End and Enter and keeps the marked entry '
          'in view', (tester) async {
        _window(tester, 500);
        final taken = <int>[];
        await pumpApp(tester, _own(_rows(count, taken.add)));
        final last = 'Entry ${count - 1}';
        await tester.sendKeyEvent(.arrowUp);
        await tester.pumpAndSettle();
        expect(_lit(tester, last), isTrue);
        expect(_inView(tester, last), isTrue);
        await tester.sendKeyEvent(.enter);
        await tester.sendKeyEvent(.arrowDown);
        await tester.pumpAndSettle();
        expect(_lit(tester, 'Entry 0'), isTrue);
        expect(_inView(tester, 'Entry 0'), isTrue);
        for (var step = 0; step < 20; step++) {
          await keyAndPump(tester, .arrowDown);
        }
        await tester.pumpAndSettle();
        expect(_lit(tester, 'Entry 20'), isTrue);
        expect(_inView(tester, 'Entry 20'), isTrue);
        await tester.sendKeyEvent(.enter);
        await tester.sendKeyEvent(.end);
        await tester.pumpAndSettle();
        expect(_inView(tester, last), isTrue);
        await tester.sendKeyEvent(.home);
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(.enter);
        expect(taken, [count - 1, 20, 0]);
      });

      testWidgets('tells a screen reader how many there are and which one it '
          'reads', (tester) async {
        final semantics = tester.ensureSemantics();
        _window(tester, 500);
        await pumpApp(
          tester,
          _own([
            const MenuHeading('First'),
            ..._rows(count),
            const MenuDivider(),
            const MenuRow(label: 'Explained at length', wrap: true),
          ]),
        );
        SemanticsNode? list;
        bool visit(SemanticsNode node) {
          if (node.scrollChildCount != null) list = node;
          node.visitChildren(visit);
          return true;
        }

        tester
            .binding
            .renderViews
            .first
            .owner!
            .semanticsOwner!
            .rootSemanticsNode!
            .visitChildren(visit);
        expect(list!.scrollChildCount, count + 1);
        await tester.sendKeyEvent(.end);
        await tester.pumpAndSettle();
        for (final (label, place) in [
          ('Entry ${count - 1}', count - 1),
          if (count == 30) ('Entry 20', 20),
        ]) {
          expect(
            tester
                .widget<IndexedSemantics>(
                  around(find.text(label), find.byType(IndexedSemantics)).first,
                )
                .index,
            place,
          );
        }
        semantics.dispose();
      });
    });
  }
}
