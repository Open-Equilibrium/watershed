import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/table_cells.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart' show pasteInto;
import 'mac_input.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;
  const note = BridgeField(
    id: 'note',
    name: 'Note',
    kind: .text,
    options: [],
    formula: '',
  );

  BridgeView view() => kit.views.firstWhere((view) => view.kind == .database);

  Future<void> layout(
    BridgeLayout layout,
    WidgetTester tester,
    List<BridgeRow> rows, {
    List<BridgeField> fields = expenseFields,
  }) async {
    await kit.show(tester, [TablePart(rows, fields: fields)]);
    kit.retab((tab) => copiedTab(tab, layout: layout));
    await tester.pumpAndSettle();
  }

  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );

  Finder card(String name) => around(find.text(name), keyed('board card'));

  List<BridgeMutation> cellsSet() => kit.applied(.setCell).toList();

  testWidgets('Paste from the menu keeps an empty table search open', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, keyed('table search'));
    final field = keyed('table search field');
    await pasteInto(tester, field, 'Rent', fromMenu: true);
    expect(tester.widget<TextField>(field).controller!.text, 'Rent');
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('Paste from the menu fills the new row before submission', (
    tester,
  ) async {
    await layout(.list, tester, []);
    await tap(tester, keyed('list new'));
    final field = keyed('new row title');
    await pasteInto(tester, field, 'Lunch', fromMenu: true);
    await key(tester, .enter);
    expect(
      kit.core.rowsOf(view().block).single.cells.single.value.text,
      'Lunch',
    );
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('an inline Board sizes cards with numbers and formulas', (
    tester,
  ) async {
    await layout(
      .board,
      tester,
      rows,
      fields: [
        ...expenseFields,
        const BridgeField(
          id: 'half',
          name: 'Half',
          kind: .formula,
          options: [],
          formula: '{amount}/2',
        ),
      ],
    );
    expectOne(inside(card('Groceries'), find.text('84.2')));
    expectOne(inside(card('Groceries'), find.text('42.1')));
  });

  testWidgets(
    'a finger hold opens the Board card menu on a laptop',
    variant: TargetPlatformVariant.only(.linux),
    (tester) async {
      await layout(.board, tester, rows);
      await tester.longPress(card('Rent'));
      await tester.pumpAndSettle();
      expectOne(find.text('Open in new tab'));
      expect(cellsSet(), isEmpty);
    },
  );

  testWidgets('drop below the last card of a short Board column', (
    tester,
  ) async {
    await layout(.board, tester, rows);
    final target = Offset(
      tester.getCenter(column('Food')).dx,
      tester.getBottomLeft(column('Home')).dy - 12,
    );
    await tester.timedDrag(
      card('Rent'),
      target - tester.getCenter(card('Rent')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(kit.nameOf(cellsSet().single.cell?.text), 'food');
  });

  testWidgets('Only fresh Lists create the Checkbox', (tester) async {
    await kit.show(tester, [
      TablePart([], fields: [expenseFields.first]),
    ]);
    kit.retab((tab) => copiedTab(tab, layout: .list));
    final original = kit.blockAt(0);
    final created = kit.change(
      mutation(.addDatabaseBlock, page: kit.page, text: 'Tasks', layout: .list),
    );
    await tester.pumpAndSettle();
    expect(kit.core.database(original).fields, hasLength(1));
    expect(
      kit.core.database(created.block!).fields.map((field) => field.kind),
      [FieldKind.text, FieldKind.checkbox],
    );
  });

  testWidgets('List toggles use the pending value even in a narrow View', (
    tester,
  ) async {
    await layout(.list, tester, [namedRow(1)]);
    await tester.binding.setSurfaceSize(const Size(380, 800));
    await tester.pumpAndSettle();
    final gate = kit.core.gate = Completer();
    final tick = find.byKey(ValueKey('tick ${kit.id('r1')}'));
    await tap(tester, tick);
    await tap(tester, tick);
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(cellsSet().map((write) => write.cell!.checked), [true, false]);
  });

  testWidgets(
    'List keeps a refused title and adds it to the chosen group on retry',
    (tester) async {
      await layout(.list, tester, rows);
      kit.retab((tab) => copiedTab(tab, group: (kit.id('category'),)));
      await tester.pumpAndSettle();
      await tap(tester, keyed('list new').first);
      final entry = keyed('new row title');
      await tester.enterText(entry, 'Lunch');
      expect(kit.applied(.addRow), isEmpty);
      kit.core.refuseNext = 1;
      await key(tester, .enter);
      expect(tester.widget<TextField>(entry).controller!.text, 'Lunch');
      await key(tester, .enter);
      await tester.enterText(entry, 'Unfinished');
      await key(tester, .escape);
      expect(kit.applied(.addRow), hasLength(1));
      final added = kit.core.rowsOf(kit.blockAt(0)).last;
      expect(
        added.cells.map((c) => c.value.text),
        containsAll(['Lunch', kit.id('food')]),
      );
    },
  );

  testWidgets('Undo takes back the last submitted List row', (tester) async {
    await layout(.list, tester, []);
    await tap(tester, keyed('list new'));
    final held = kit.core.gate = Completer<void>();
    for (final title in ['First', 'Second']) {
      await tester.enterText(keyed('new row title'), title);
      await key(tester, .enter);
    }
    unawaited(kit.workspace.undo());
    await letArrive(tester, held);
    final saved = kit.core.rowsOf(view().block);
    expect(saved.single.cells.single.value.text, 'First');
  });

  testWidgets('the next List title can start before the next frame', (
    tester,
  ) async {
    await layout(.list, tester, []);
    await tap(tester, keyed('list new'));
    final entry = keyed('new row title');
    await tester.enterText(entry, 'First');
    final system = MacInput(tester)..hear();
    await tester.sendKeyEvent(.enter);
    system.hear();
    await system.type('S');
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(entry).controller!.text, 'S');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('List arrows reach the Tick, title editor and next entry', (
    tester,
  ) async {
    await layout(.list, tester, [namedRow(1)]);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .arrowDown);
    await key(tester, .arrowLeft);
    await key(tester, .space);
    expect(cellsSet().single.cell!.checked, isTrue);
    await key(tester, .arrowRight);
    await key(tester, .f2);
    await tester.enterText(
      inside(keyed('cell editor'), find.byType(TextField)),
      'First',
    );
    await key(tester, .enter);
    expect(cellsSet().last.cell!.text, 'First');
    await key(tester, .arrowDown);
    await key(tester, .enter);
    await tester.enterText(keyed('new row title'), 'Second');
    await key(tester, .escape);
    await key(tester, .arrowUp);
    await key(tester, .f2);
    expectOne(keyed('cell editor'));
    expect(kit.applied(.addRow), isEmpty);
  });

  testWidgets('a Board day move keeps the time and zone', (tester) async {
    const time = 'T14:30[Europe/Vienna]';
    await layout(.board, tester, [
      expenseRow('r1', 'Lunch', '2026-07-14$time', 'food', 1, true),
      expenseRow('r2', 'Rent', '2026-07-15', 'home', 80, true),
    ]);
    kit.retab(
      (tab) => copiedTab(tab, group: (kit.id('date'),), groupUnit: .day),
    );
    await tester.pumpAndSettle();
    await tester.timedDrag(
      card('Lunch'),
      tester.getCenter(card('Rent')) - tester.getCenter(card('Lunch')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(cellsSet().single.cell!.text, '2026-07-15$time');
  });

  testWidgets('dragging a card to another column sets its '
      'value', (tester) async {
    await layout(.board, tester, rows);
    await tester.timedDrag(
      card('Rent'),
      tester.getCenter(card('Electricity')) -
          tester.getCenter(card('Rent')) -
          const Offset(0, 10),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(.moveRow).single;
    expect((kit.nameOf(moved.row), kit.nameOf(moved.after)), ('r3', null));
    await tester.timedDrag(
      card('Groceries'),
      tester.getCenter(column('Home')) - tester.getCenter(card('Groceries')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = cellsSet().single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), kit.nameOf(set.cell?.text)),
      ('r1', 'category', 'home'),
    );
    await tap(tester, find.byKey(const Key('table fields')));
    await tap(tester, find.byKey(Key('card field ${kit.id('amount')}')));
    await tap(tester, find.text('Default fields'));
    expect(view().tabs.first.cards, isNull);
  });

  testWidgets('the first value typed into a card’s row keeps a chosen Text '
      'field and gives a new field its kind', (tester) async {
    await layout(.board, tester, rows, fields: [...expenseFields, note]);
    await tap(tester, card('Groceries'));
    final popover = find.byKey(const Key('row popover'));
    await tester.enterText(inside(popover, find.byType(TextField)).last, '12');
    await key(tester, .escape);
    BridgeField last() => kit.core.database(kit.blockAt(0)).fields.last;
    BridgeCell value() => kit.core
        .rowsOf(kit.blockAt(0))
        .first
        .cells
        .firstWhere((cell) => cell.field == last().id)
        .value;
    expect((last().kind, value().text), (FieldKind.text, '12'));

    await kit.workspace.direct(
      (workspace) => workspace.addFoundField(table: kit.blockAt(0)),
      (_) => null,
    );
    await tester.pumpAndSettle();
    await tap(tester, card('Groceries'));
    await tester.enterText(inside(popover, find.byType(TextField)).last, '5%');
    await key(tester, .escape);
    expect((last().kind, value().number), (FieldKind.number, 0.05));
  });

  testWidgets('a row’s fields change in its popover with the Table’s pickers, '
      'and its ··· deletes the row', (tester) async {
    await layout(.board, tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    await tap(tester, find.byKey(Key('pick ${kit.id('category')}')));
    await tap(tester, find.text('Food').last);
    await tap(tester, find.byKey(Key('pick ${kit.id('date')}')));
    await tester.enterText(
      inside(find.byType(DatePicker), find.byType(TextField)),
      '2026-11-15',
    );
    await key(tester, .enter);
    await tap(
      tester,
      inside(
        popover,
        find.byWidgetPredicate(
          (widget) => widget is CellView && widget.kind == .checkbox,
        ),
      ),
    );
    final amount = find
        .descendant(of: popover, matching: find.byType(TextField))
        .at(1);
    await tester.enterText(amount, '120');
    await pressDone(tester);
    expect(
      [
        for (final set in cellsSet())
          (
            kit.nameOf(set.field),
            switch (set.cell?.kind) {
              .checkbox => set.cell!.checked,
              .number => set.cell!.number,
              _ => kit.nameOf(set.cell?.text),
            },
          ),
      ],
      [
        ('category', 'food'),
        ('date', '2026-11-15'),
        ('paid', true),
        ('amount', 120.0),
      ],
    );

    await key(tester, .escape);
    await tap(tester, card('Rent'));
    await tap(tester, find.byKey(const Key('row popover actions')));
    await tap(tester, find.text('Delete row'));
    expect(kit.core.rowsOf(view().block).map((r) => kit.nameOf(r.id)), [
      'r1',
      'r2',
    ]);
  });

  late DateTime now;
  setUp(() => now = .now());
  String day(int month, int day) =>
      DateFormat('yyyy-MM-dd')
          .format(DateTime(now.year, now.month + month, day));

  Finder dayCell(String date) => find.byKey(Key('day $date'));

  Finder textIn(Finder area, String text) => inside(area, find.text(text));

  Finder onDay(String date, String text) => textIn(dayCell(date), text);

  testWidgets('the Board column is part of the spoken card', (tester) async {
    await layout(.board, tester, rows);
    await tabTo(tester, card('Groceries'));
    expect(tester.getSemantics(find.text('Groceries')).value, contains('Food'));
  });

  testWidgets('the wide Calendar date is part of the spoken entry', (
    tester,
  ) async {
    final date = day(0, 12);
    await layout(.calendar, tester, [
      expenseRow('r1', 'Lunch', date, 'food', 1, true),
    ]);
    expect(
      tester.getSemantics(onDay(date, 'Lunch')).value,
      allOf(contains('12'), contains(DateFormat.MMMM().format(now))),
    );
  });

  testWidgets('Calendar distinguishes equal clocks in different zones', (
    tester,
  ) async {
    final date = day(0, 3);
    await layout(.calendar, tester, [
      expenseRow('r1', 'Lunch', '${date}T12:00[Asia/Tokyo]', 'food', 1, true),
      expenseRow(
        'r2',
        'Call',
        '${date}T12:00[America/New_York]',
        'home',
        2,
        true,
      ),
    ]);
    final place = find.textContaining(RegExp('Tokyo|New York'));
    await tester.binding.setSurfaceSize(const Size(1500, 900));
    await tester.pumpAndSettle();
    await tap(tester, keyed('arrange'));
    expect(inside(dayCell(date), place), findsWidgets);
    await key(tester, .escape);
    await tester.binding.setSurfaceSize(const Size(700, 500));
    await tester.pumpAndSettle();
    await tester.ensureVisible(dayCell(date));
    await tester.pumpAndSettle();
    await tap(tester, dayCell(date));
    final list = keyed('day list');
    expectOne(textIn(list, 'Lunch'));
    expectOne(textIn(list, 'Call'));
    expect(inside(list, place), findsWidgets);
    expect(inside(list, find.byTooltip(RegExp(r'\d+:\d+'))), findsWidgets);
  });

  testWidgets('a month marks today independently of selection', (tester) async {
    await pumpApp(tester, MonthDays(locale: 'en_US', day: null, onDay: (_) {}));
    expectOne(find.bySemanticsLabel(RegExp('Today')));
  });

  testWidgets('a wide Calendar is one Tab stop whose arrows reach the days', (
    tester,
  ) async {
    await layout(.calendar, tester, const []);
    final first = find
        .byWidgetPredicate((widget) => '${widget.key}'.contains('add on '))
        .first;
    final at = DateTime.parse(
      RegExp(r'\d{4}-\d\d-\d\d').stringMatch('${tester.widget(first).key}')!,
    );
    await tabTo(tester, first);
    await key(tester, .arrowRight);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    final added = kit.core.rowsOf(view().block).single;
    expect(
      added.cells.map((cell) => cell.value.text),
      contains(
        DateFormat('yyyy-MM-dd').format(at.add(const Duration(days: 8))),
      ),
    );
  });

  testWidgets('a narrow day lists untimed entries first and opens one by key', (
    tester,
  ) async {
    final date = day(0, 3);
    await layout(.calendar, tester, [
      expenseRow(
        'r1',
        'Dinner',
        '${date}T18:00[Europe/Vienna]',
        'food',
        22,
        true,
      ),
      expenseRow('r2', 'Rent', date, 'home', 80, true),
      expenseRow(
        'r3',
        'Coffee',
        '${date}T09:30[Europe/Vienna]',
        'food',
        4,
        true,
      ),
    ]);
    await tester.binding.setSurfaceSize(const Size(700, 360));
    await tester.pumpAndSettle();
    await tester.ensureVisible(dayCell(date));
    await tester.pumpAndSettle();
    await tap(tester, dayCell(date));
    final list = find.byKey(const Key('day list'));
    expectOne(list);
    await key(tester, .escape);
    expectNone(list);
    await key(tester, .enter);
    expectOne(list);
    double top(String title) => tester.getTopLeft(textIn(list, title)).dy;
    expect(top('Rent'), lessThan(top('Coffee')));
    expect(top('Coffee'), lessThan(top('Dinner')));
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expectNone(list);
    expectOne(
      find.byWidgetPredicate(
        (w) => w is EditableText && w.controller.text == 'Rent',
      ),
    );
    await key(tester, .escape);
    await key(tester, .enter);
    expectOne(list);
  });

  testWidgets('a full day at the edge of a small window lists every entry and '
      'gives one to another day', (tester) async {
    final first = DateTime(now.year, now.month, 10);
    final saturday = 10 + (6 - first.weekday) % 7;
    final date = day(0, saturday);
    final other = day(0, saturday - 2);
    await layout(.calendar, tester, [
      for (var at = 0; at < 40; at++)
        expenseRow('r$at', 'Entry $at ${'long ' * 30}', date, 'food', 1, true),
      expenseRow('alone', 'Alone', other, 'food', 1, true),
    ]);
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    await tester.ensureVisible(dayCell(date));
    await tester.pumpAndSettle();
    final semantics = tester.ensureSemantics();
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel(RegExp(r', 40 entries$')));
    expectOne(find.bySemanticsLabel(RegExp(r', 1 entry$')));
    semantics.dispose();
    await tap(tester, dayCell(date));
    final list = find.byKey(const Key('day list'));
    final room = tester.getRect(list);
    expect(
      (Offset.zero & const Size(400, 360)).expandToInclude(room).size,
      const Size(400, 360),
    );
    await key(tester, .end);
    await key(tester, .arrowUp);
    final last = inside(list, find.textContaining('Entry 39'));
    expect(room.contains(tester.getCenter(last)), isTrue);
    final held = await tester.startGesture(tester.getCenter(last));
    await tester.pump(const Duration(seconds: 1));
    await held.moveTo(tester.getCenter(dayCell(other)));
    await tester.pumpAndSettle();
    await held.up();
    await tester.pumpAndSettle();
    final moved = cellsSet().single;
    expect(
      (kit.nameOf(moved.row), kit.nameOf(moved.cell!.text)),
      ('r39', other),
    );
  });

  testWidgets('dragging a row to another day changes its date', (tester) async {
    await layout(.calendar, tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    final from = onDay(day(0, 3), 'Groceries');
    await tester.timedDrag(
      from,
      tester.getCenter(dayCell(day(0, 18))) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = kit.applied(.setCell).single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), kit.nameOf(set.cell?.text)),
      ('r1', 'date', day(0, 18)),
    );
    await tap(tester, find.text('Week'));
    await tap(tester, find.byKey(const Key('next month')));
    final shown = dayCell(day(0, 9 - DateTime(now.year, now.month).weekday));
    expectOne(shown);

    await tester.binding.setSurfaceSize(const Size(400, 900));
    await tester.pumpAndSettle();
    expect(
      tester.getSize(textIn(find.byKey(const Key('table date')), 'Date')).width,
      greaterThan(20),
    );
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(shown));
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    expectOne(inside(shown, find.bySemanticsLabel(RegExp('Add a row on'))));
    await tap(tester, find.byKey(const Key('previous month')));
    expectNone(shown);
  });

  Future<void> newCard(WidgetTester tester) async {
    await layout(.board, tester, rows);
    await tap(tester, textIn(column('Food'), 'New'));
  }

  final popupFields = inside(keyed('row popover'), find.byType(TextField));

  for (final (pending, again) in [
    (false, false),
    (true, false),
    (true, true),
  ]) {
    testWidgets(
      'deleted title stays unsent, pending=$pending, edit again=$again',
      (tester) async {
        await layout(
          .board,
          tester,
          [],
          fields: [
            expenseFields.first,
            note,
            expenseFields.firstWhere((f) => f.id == 'category'),
          ],
        );
        final held = Completer<void>();
        if (pending) kit.core.gate = held;
        kit.core.gatedKinds = {.addRow};
        await tap(tester, textIn(column('Food'), 'New'));
        tester.testTextInput.enterText('Dinner');
        await tester.pump();
        final block = view().block;
        kit.change(mutation(.removeField, block: block, field: kit.id('name')));
        await tester.pumpAndSettle();
        await key(tester, .enter);
        if (again) {
          await tester.enterText(popupFields.first, 'New note');
          await key(tester, .enter);
        }
        if (pending) await letArrive(tester, held);
        final after = kit.core.rowsOf(block).single;
        expect(
          after.cells
              .where((c) => c.field == kit.id('note'))
              .map((c) => c.value.text),
          [if (again) 'New note'],
        );
        expect(await kit.workspace.mayClose(() {}), isFalse);
        await tester.pumpAndSettle();
        expectOne(find.text('Dinner'));
        expectOne(find.textContaining('The field is gone.'));
        await tap(tester, find.text('Discard change'));
        expect(await kit.workspace.mayClose(() {}), isTrue);
      },
    );
  }

  testWidgets('a refused filtered Board title can be retried', (tester) async {
    await layout(.board, tester, rows);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: kit.id('name'),
            matches: .contains,
            value: cell(.text, text: 'Dinner'),
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, textIn(column('Food'), 'New'));
    kit.core.refuseKinds = {.setCell};
    tester.testTextInput.enterText('Dinner party');
    await key(tester, .enter);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await tester.pumpAndSettle();
    kit.core.refuseKinds.clear();
    expectOne(find.text('Try again'));
    await tap(tester, find.text('Try again'));
    await key(tester, .escape);
    expectOne(textIn(column('Food'), 'Dinner party'));
  });

  Future<Completer<void>> startTitle(WidgetTester tester) async {
    await layout(.board, tester, rows);
    final held = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addRow};
    await tap(tester, textIn(column('Food'), 'New'));
    tester.testTextInput.enterText('Dinner');
    await key(tester, .enter);
    return held;
  }

  testWidgets('Undo takes back a submitted title before the new card', (
    tester,
  ) async {
    final held = await startTitle(tester);
    final block = view().block;
    unawaited(kit.workspace.undo());
    await letArrive(tester, held);
    final undone = kit.core.rowsOf(block);
    expect(undone, hasLength(rows.length + 1));
    expect(
      undone.last.cells.map((c) => c.value.text),
      isNot(contains('Dinner')),
    );
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    expect(
      kit.core.rowsOf(block).last.cells.map((c) => c.value.text),
      contains('Dinner'),
    );
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  for (final mode in [
    'pending',
    'retry',
    'focused retry',
    'clear',
    'arrived',
    'later',
  ]) {
    testWidgets('correcting a pending Board title, $mode', (tester) async {
      final held = await startTitle(tester);
      final retry = mode.endsWith('retry');
      if (retry) kit.core.refuseKinds = {.addRow};
      if (mode == 'later') await letArrive(tester, held);
      final last = mode == 'clear' ? '' : 'Dinner party';
      await tester.enterText(popupFields.first, last);
      if (mode == 'arrived') await letArrive(tester, held);
      if (mode != 'focused retry') await key(tester, .enter);
      if (!held.isCompleted) await letArrive(tester, held);
      if (retry) {
        expect(await kit.workspace.mayClose(() {}), isFalse);
        await tester.pumpAndSettle();
        expectOne(find.text(last));
        expectNone(find.text('Dinner'));
        kit.core.refuseKinds.clear();
        await tap(tester, find.text('Try again'));
      }
      final stored = kit.core
          .rowsOf(view().block)
          .last
          .cells
          .where((c) => c.field == kit.id('name'));
      expect(stored.map((c) => c.value.text), [if (last.isNotEmpty) last]);
      expect(cellsSet().length, switch (mode) {
        'clear' => 0,
        'later' => 2,
        _ => 1,
      });
      expect(await kit.workspace.mayClose(() {}), isTrue);
    });
  }

  for (final adding in [false, true]) {
    for (final refused in [false, true]) {
      testWidgets(
        'typing back the Board title, adding=$adding, refused=$refused',
        (tester) async {
          final creating = adding ? await startTitle(tester) : null;
          if (!adding) {
            await layout(.board, tester, rows);
            await tap(tester, card('Groceries'));
          }
          final block = view().block;
          final held = kit.core.gate = Completer<void>();
          kit.core.gatedKinds = {.setCell};
          if (creating != null) {
            await letArrive(tester, creating);
          } else {
            await tester.enterText(popupFields.first, 'Dinner');
            await key(tester, .enter);
          }
          if (refused) {
            kit.core.refuseNext = 1;
            await letArrive(tester, held);
          }
          final original = adding ? '' : 'Groceries';
          await tester.enterText(popupFields.first, original);
          await key(tester, .escape);
          if (!refused) await letArrive(tester, held);
          final current = kit.core.rowsOf(block);
          final row = adding ? current.last : current.first;
          expect(
            row.cells
                .where((c) => c.field == kit.id('name'))
                .map((c) => c.value.text),
            [if (!adding) original],
          );
          expect(await kit.workspace.mayClose(() {}), isTrue);
        },
      );
    }
  }

  for (final action in ['Enter', 'quit', 'Page', 'View', 'type again']) {
    testWidgets('Board title before the first frame after creation, $action', (
      tester,
    ) async {
      final held = await startTitle(tester);
      final block = view().block;
      await tester.enterText(popupFields.first, 'Dinner party');
      held.complete();
      await tester.idle();
      switch (action) {
        case 'Enter':
          await tester.sendKeyEvent(.enter);
        case 'quit':
          expect(await kit.workspace.mayClose(() {}), isTrue);
        case 'Page':
          kit.workspace.open.value = null;
        case 'View':
          kit.retab((tab) => copiedTab(tab, layout: .table));
        case 'type again':
          tester.testTextInput.enterText('Dinner');
          await tester.sendKeyEvent(.enter);
      }
      await tester.pumpAndSettle();
      expect(await kit.workspace.mayClose(() {}), isTrue);
      expect(cellsSet().map((c) => c.cell?.text), [
        'Dinner party',
        if (action == 'type again') 'Dinner',
      ]);
      expect(
        kit.core.rowsOf(block).last.cells.map((c) => c.value.text),
        contains(cellsSet().last.cell!.text),
      );
    });
  }

  testWidgets('a moved existing card keeps the caret in its title', (
    tester,
  ) async {
    await layout(.board, tester, rows);
    await tap(tester, card('Groceries'));
    await tester.enterText(popupFields.first, 'Dinner');
    final block = view().block;
    final id = kit.id('r1');
    kit.change(
      mutation(
        .setCell,
        block: block,
        row: id,
        field: kit.id('category'),
        cell: cell(.select, text: kit.id('home')),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(popupFields.first).focusNode!.hasPrimaryFocus,
      isTrue,
    );
  });

  for (final pending in [false, true]) {
    testWidgets(
      'Escape during Board composition stays with the input method, pending=$pending',
      (tester) async {
        await layout(.board, tester, rows);
        final held = Completer<void>();
        if (pending) kit.core.gate = held;
        kit.core.gatedKinds = {.addRow};
        await tap(tester, textIn(column('Food'), 'New'));
        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: 'ni',
            selection: .collapsed(offset: 2),
            composing: TextRange(start: 0, end: 2),
          ),
        );
        if (pending) await letArrive(tester, held);
        await key(tester, .escape);
        expectOne(keyed('row popover'));
        expect(cellsSet().any((c) => c.cell?.text == 'ni'), isFalse);
      },
    );
  }

  for (final submit in [false, true]) {
    testWidgets('a refused Board addition keeps its title, Enter=$submit', (
      tester,
    ) async {
      await layout(.board, tester, rows);
      final added = kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addRow};
      kit.core.refuseKinds = {.addRow};
      await tap(tester, textIn(column('Food'), 'New'));
      tester.testTextInput.enterText('Dinner');
      if (submit) await key(tester, .enter);
      await letArrive(tester, added);
      expectOne(find.text('Dinner'));
      expect(await kit.workspace.mayClose(() {}), isFalse);
      await tap(tester, find.text('Try again'));
      expectOne(find.text('Dinner'));
      kit.core.refuseKinds.clear();
      await tap(tester, find.text('Try again'));
      expectOne(textIn(column('Food'), 'Dinner'));
      expect(await kit.workspace.mayClose(() {}), isTrue);
    });
  }

  testWidgets('a concurrent title change survives local submit', (
    tester,
  ) async {
    await newCard(tester);
    tester.testTextInput.enterText('Dinner');
    final block = view().block;
    final id = kit.core.rowsOf(block).last.id;
    kit.change(
      mutation(
        .setCell,
        block: block,
        row: id,
        field: kit.id('name'),
        cell: cell(.text, text: 'Other'),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(
      kit.core.rowsOf(block).last.cells.map((c) => c.value.text),
      contains('Other'),
    );
    expectOne(textIn(keyed('row popover'), 'Dinner'));
    expectOne(inside(keyed('unsaved value'), find.textContaining('Other')));
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await tap(tester, find.text('Discard change'));
    expectOne(keyed('row popover'));
    final title = inside(keyed('row popover'), find.byType(TextField)).first;
    expect(tester.widget<TextField>(title).controller!.text, 'Other');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('the row shortcut works in the title', (tester) async {
    await newCard(tester);
    final id = kit.core.rowsOf(view().block).last.id;
    await chord(
      tester,
      defaultTargetPlatform == .linux ? .controlLeft : .metaLeft,
      .enter,
    );
    expectNone(keyed('row popover'));
    expect(kit.workspace.open.value?.row, id);
  }, variant: const TargetPlatformVariant({.linux, .macOS}));

  testWidgets('a refused title save leaves focus in Amount', (tester) async {
    await newCard(tester);
    final held = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.setCell};
    kit.core.refuseKinds = {.setCell};
    tester.testTextInput.enterText('Dinner');
    final fields = inside(keyed('row popover'), find.byType(TextField));
    await tap(tester, fields.at(1));
    expect(
      tester.widget<TextField>(fields.at(1)).focusNode!.hasPrimaryFocus,
      isTrue,
    );
    await letArrive(tester, held);
    tester.testTextInput.enterText('12');
    await tester.pump();
    expect(tester.widget<TextField>(fields.first).controller!.text, 'Dinner');
    expect(tester.widget<TextField>(fields.at(1)).controller!.text, '12');
  });

  testWidgets('a Board title accepts typing before the row arrives', (
    tester,
  ) async {
    await layout(.board, tester, rows);
    final added = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addRow};
    await tap(tester, textIn(column('Food'), 'New'));
    kit.workspace.dropPendingPlacements();
    tester.testTextInput.enterText('Dinner');
    await key(tester, .enter);
    await letArrive(tester, added);
    expect(
      kit.core.rowsOf(view().block).last.cells.map((c) => c.value.text),
      contains('Dinner'),
    );
    final title = inside(keyed('row popover'), find.byType(TextField)).first;
    await tester.enterText(title, 'Supper');
    kit.core.refuseKinds = {.setCell};
    await pressDone(tester);
    expectOne(keyed('unsaved value'));
    expect(tester.widget<TextField>(title).controller!.text, 'Supper');
  });

  for (final board in [true, false]) {
    final kind = board ? BridgeLayout.board : BridgeLayout.calendar;
    for (final (wait, interrupted) in [
      ('immediate', false),
      ('write', true),
      ('read', true),
      ('read', false),
    ]) {
      testWidgets(
        'adding a row in ${kind.name}, $wait, interrupted=$interrupted',
        (tester) async {
          final date = day(0, 7);
          await layout(kind, tester, board ? rows : const []);
          if (!board) {
            final mouse = await tester.createGesture(kind: .mouse);
            await mouse.addPointer(location: tester.getCenter(dayCell(date)));
            addTearDown(mouse.removePointer);
            await tester.pumpAndSettle();
          }
          final core = kit.core;
          if (wait == 'write') {
            core.gate = Completer<void>();
            core.gatedKinds = {.addRow};
          } else if (wait == 'read') {
            core.deferred = [];
            core.deferredKinds = {board ? .groups : .rows};
          }
          await tap(
            tester,
            board
                ? textIn(column('Food'), 'New')
                : find.byKey(Key('add on $date')),
          );
          if (interrupted) kit.workspace.dropPendingPlacements();
          if (!interrupted && wait == 'read') {
            kit.workspace.dropPendingPlacements();
            tester.testTextInput.enterText('Early');
            await tester.pump();
          }
          core.gate?.complete();
          core.deferredKinds = {};
          for (final read in core.deferred ?? <Completer<void>>[]) {
            read.complete();
          }
          await tester.pumpAndSettle();
          expect(kit.applied(.addRow).single.last, isTrue);
          final added = core.rowsOf(view().block).last;
          final set = added.cells.single;
          expect((
            kit.nameOf(set.field),
            kit.nameOf(set.value.text),
          ), board ? ('category', 'food') : ('date', date));
          final popup = find.byKey(const Key('row popover'));
          expect(popup, interrupted ? findsNothing : findsOneWidget);
          if (!interrupted) {
            if (wait == 'immediate') {
              await key(tester, .escape);
              await tap(
                tester,
                board ? card('Untitled') : onDay(date, 'Untitled'),
              );
              await tapAt(
                tester,
                tester.getCenter(inside(popup, find.text('Untitled')).first),
              );
            }
            final title = inside(popup, find.byType(TextField)).first;
            expect(
              tester.widget<TextField>(title).focusNode!.hasPrimaryFocus,
              isTrue,
            );
            if (wait == 'read') {
              expect(tester.widget<TextField>(title).controller!.text, 'Early');
              tester.testTextInput.enterText('Early bird');
              await pressDone(tester);
              expect(cellsSet().last.cell?.text, 'Early bird');
              await kit.workspace.undo();
              final restored = core
                  .rowsOf(view().block)
                  .singleWhere((r) => r.id == added.id);
              expect(restored.cells.single.field, set.field);
              expect(restored.cells.single.value.text, set.value.text);
            }
          }
          kit.workspace.dropPendingPlacements();
          await tester.pumpAndSettle();
          expect(popup, interrupted ? findsNothing : findsOneWidget);
          await kit.workspace.undo();
          expect(
            core.rowsOf(view().block).map((r) => r.id),
            isNot(contains(added.id)),
          );
        },
      );
    }
  }
}
