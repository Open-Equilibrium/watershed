import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'builds.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

String _iso(DateTime day) => day.toIso8601String().substring(0, 10);

void main() {
  final month = DateTime.now();

  List<BridgeRow> rows(int count) => [
    for (var index = 0; index < count; index++)
      expenseRow(
        'r$index',
        'Row $index',
        _iso(DateTime(month.year, month.month, 1 + index % 28)),
        index.isEven ? 'food' : 'home',
        index * 1.5,
        false,
      ),
  ];

  Future<TestGesture> mouse(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    addTearDown(mouse.removePointer);
    return mouse;
  }

  for (final count in [30, 500]) {
    testWidgets('a Table of $count rows builds the rows the pointer and the '
        'selection touch, no other', (tester) async {
      final kit = CoreKit();
      await kit.show(tester, [TablePart(rows(count))]);
      await tester.pumpAndSettle();
      final pointer = await mouse(tester);
      Future<int> over(String title) => buildsOf(() async {
        await pointer.moveTo(tester.getCenter(find.text(title)));
        await tester.pumpAndSettle();
      });
      Color? color(String title) =>
          (tester
                      .widget<Container>(
                        find
                            .ancestor(
                              of: find.text(title),
                              matching: find.byWidgetPredicate(
                                (widget) =>
                                    widget is Container &&
                                    widget.decoration is BoxDecoration &&
                                    '${widget.key}'.contains('cell '),
                              ),
                            )
                            .first,
                      )
                      .decoration!
                  as BoxDecoration)
              .color;
      await over('Row 1');
      expect(await over('Row 3'), lessThan(400));
      expect(color('Row 1'), WsPalette.light.card);
      expect(color('Row 3'), WsPalette.light.hover);

      await tester.tap(find.text('Row 2'));
      await tester.pumpAndSettle();
      Future<int> press(LogicalKeyboardKey key) => buildsOf(() async {
        await tester.sendKeyEvent(key);
        await tester.pumpAndSettle();
      });
      await press(.arrowDown);
      expect(await press(.arrowDown), lessThan(400));

      await tester.sendKeyDownEvent(.shiftLeft);
      expect(await press(.arrowUp), lessThan(400));
      await tester.sendKeyUpEvent(.shiftLeft);

      kit.change(
        mutation(
          .setCell,
          block: kit.views.first.block,
          row: kit.id('r3'),
          field: kit.id('amount'),
          cell: cell(.number, number: 777),
        ),
      );
      await tester.pumpAndSettle();
      expectOne(find.text('777'));
    }, variant: TargetPlatformVariant.only(.macOS));

    testWidgets('a Calendar of $count rows builds the day under the pointer, '
        'no other', (tester) async {
      final kit = CoreKit();
      await kit.show(tester, [TablePart(rows(count))]);
      final view = kit.views.first;
      kit.change(
        mutation(
          .setTabLayout,
          page: kit.page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: BridgeLayout.calendar,
        ),
      );
      await tester.pumpAndSettle();
      final pointer = await mouse(tester);
      Finder day(int day) => find.byKey(
        Key('day ${_iso(DateTime(month.year, month.month, day))}'),
      );
      Finder add(int day) => find.byKey(
        Key('add on ${_iso(DateTime(month.year, month.month, day))}'),
      );
      Future<int> over(int at) => buildsOf(() async {
        await pointer.moveTo(tester.getTopLeft(day(at)) + const Offset(60, 8));
        await tester.pumpAndSettle();
      });
      await over(9);
      expectOne(add(9));
      expect(await over(11), lessThan(100));
      expectNone(add(9));
      expectOne(add(11));
    }, variant: TargetPlatformVariant.only(.macOS));
  }
}
