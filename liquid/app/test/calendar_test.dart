import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  final now = DateTime.now();
  String day(int month, int day) =>
      DateFormat('yyyy-MM-dd')
          .format(DateTime(now.year, now.month + month, day));

  Future<void> calendar(WidgetTester tester, List<BridgeRow> rows) async {
    await kit.show(tester, [TablePart(rows)]);
    final view = kit.fake.views[kit.page]!.firstWhere(
      (view) => view.kind == BridgeBlockKind.database,
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabLayout,
        page: kit.page,
        view: view.id,
        tab: view.tabs.first.id,
        layout: BridgeLayout.calendar,
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder dayCell(String date) => find.byKey(Key('day $date'));

  Finder textIn(Finder area, String text) =>
      find.descendant(of: area, matching: find.text(text));

  Finder onDay(String date, String text) => textIn(dayCell(date), text);

  final dayList = find.byKey(const Key('day list'));

  testWidgets('a chip shows the fields its tab chooses after its title', (
    tester,
  ) async {
    await calendar(tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    expect(onDay(day(0, 3), 'Groceries'), findsOneWidget);
    expect(onDay(day(0, 3), 'Groceries · 84.2'), findsNothing);
    final view = kit.fake.views[kit.page]!.firstWhere(
      (view) => view.kind == BridgeBlockKind.database,
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabCards,
        page: kit.page,
        view: view.id,
        tab: view.tabs.first.id,
        cardFields: const ['amount'],
      ),
    );
    await tester.pumpAndSettle();
    expect(onDay(day(0, 3), 'Groceries · 84.2'), findsOneWidget);
  });

  testWidgets('dragging a row to another day changes its date', (tester) async {
    await calendar(tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    final from = onDay(day(0, 3), 'Groceries');
    await tester.timedDrag(
      from,
      tester.getCenter(dayCell(day(0, 18))) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect((set.row, set.field, set.cell?.text), ('r1', 'date', day(0, 18)));
  });

  testWidgets('＋ on a day whose row shows only after a person input opens '
      'nothing', (tester) async {
    final date = day(0, 7);
    await calendar(tester, const []);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(dayCell(date)));
    await tester.pumpAndSettle();
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.rows};
    await tap(tester, find.byKey(Key('add on $date')));
    kit.workspace.dropPendingPlacements();
    kit.fake.deferredKinds = {};
    for (final read in [...kit.fake.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.addRow), hasLength(1));
    expectNone(find.byKey(const Key('row popover')));
    kit.fake.deferred = null;
    kit.fake.deferredKinds = BridgeQueryKind.values.toSet();
    await mouse.removePointer();
  });

  testWidgets('＋ on a day whose row shows with no input since ＋ opens its '
      'popover, and later input leaves it open', (tester) async {
    final date = day(0, 7);
    await calendar(tester, const []);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(dayCell(date)));
    await tester.pumpAndSettle();
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.rows};
    await tap(tester, find.byKey(Key('add on $date')));
    kit.fake.deferredKinds = {};
    for (final read in [...kit.fake.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
    kit.workspace.dropPendingPlacements();
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
    kit.fake.deferred = null;
    kit.fake.deferredKinds = BridgeQueryKind.values.toSet();
    await mouse.removePointer();
  });

  testWidgets('＋ on a day whose add finishes after a person input adds the '
      'row and opens nothing', (tester) async {
    final date = day(0, 7);
    await calendar(tester, const []);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(dayCell(date)));
    await tester.pumpAndSettle();
    kit.fake.gate = Completer<void>();
    kit.fake.gatedKinds = {BridgeMutationKind.addRow};
    await tap(tester, find.byKey(Key('add on $date')));
    kit.workspace.dropPendingPlacements();
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.addRow), hasLength(1));
    expectNone(find.byKey(const Key('row popover')));
    kit.fake.gate = null;
    kit.fake.gatedKinds = null;
    await mouse.removePointer();
  });

  testWidgets('＋ on a hovered day adds a row with that date', (tester) async {
    final date = day(0, 7);
    await calendar(tester, const []);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(dayCell(date)));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('add on $date')));
    expect(kit.applied(BridgeMutationKind.addRow), hasLength(1));
    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect((set.field, set.cell?.text), ('date', date));
    expect(find.byKey(const Key('row popover')), findsOneWidget);
    await mouse.removePointer();
  });

  testWidgets('Week shows seven days from Monday, with the same chips, and '
      'the next week after it', (tester) async {
    final first = DateTime(now.year, now.month);
    final monday = first.subtract(
      Duration(days: (first.weekday - DateTime.monday) % 7),
    );
    String iso(int days) =>
        DateFormat('yyyy-MM-dd')
            .format(DateTime(monday.year, monday.month, monday.day + days));
    await calendar(tester, [
      expenseRow('r1', 'Groceries', iso(2), 'food', 84.2, true),
    ]);
    await tap(tester, find.text('Week'));
    expectOne(dayCell(iso(0)));
    expectOne(dayCell(iso(6)));
    expectNone(dayCell(iso(7)));
    expectOne(onDay(iso(2), 'Groceries'));
    await tap(tester, find.byKey(const Key('next month')));
    expectOne(dayCell(iso(7)));
    expectNone(dayCell(iso(0)));
    final set = kit.applied(BridgeMutationKind.setTabWeek).single;
    expect(set.on_, isTrue);
  });

  testWidgets('an undated row opened from No date stays open on a reload', (
    tester,
  ) async {
    await calendar(tester, [namedRow(3)]);
    await tester.ensureVisible(find.text('No date · 1'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('No date · 1'));
    await tap(tester, textIn(dayList, 'Row 3'));
    expect(find.byKey(const Key('row popover')), findsOneWidget);
    kit.fake.putRows(kit.page, kit.fake.rows.keys.single, [namedRow(3)]);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('row popover')), findsOneWidget);
  });
}
