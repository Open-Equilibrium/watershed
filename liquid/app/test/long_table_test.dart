import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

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
