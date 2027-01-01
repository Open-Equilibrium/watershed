import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;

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
    testWidgets(
      'the Calendar offers Add on the hovered day among $count rows',
      (tester) async {
        final kit = CoreKit();
        await kit.show(tester, [TablePart(rows(count))]);
        kit.retab((tab) => copiedTab(tab, layout: BridgeLayout.calendar));
        await tester.pumpAndSettle();
        final pointer = await mouse(tester);
        Finder day(int day) => find.byKey(
          Key('day ${_iso(DateTime(month.year, month.month, day))}'),
        );
        Finder add(int day) => find
            .byKey(
              Key('add on ${_iso(DateTime(month.year, month.month, day))}'),
            )
            .hitTestable();
        Future<void> over(int at) async {
          await pointer.moveTo(
            tester.getTopLeft(day(at)) + const Offset(60, 8),
          );
          await tester.pumpAndSettle();
        }

        await over(9);
        expectOne(add(9));
        await over(11);
        expectNone(add(9));
        expectOne(add(11));
      },
      variant: TargetPlatformVariant.only(.macOS),
    );
  }
}
