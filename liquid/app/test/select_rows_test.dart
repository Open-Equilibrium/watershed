import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/row_picks.dart';
import 'package:liquid/src/workspace/table_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart' show assignOf;

const _tags = BridgeField(
  id: 'tags',
  name: 'Tags',
  kind: .select,
  options: [
    BridgeOption(id: 'web', name: 'Web', color: 1),
    BridgeOption(id: 'app', name: 'App', color: 2),
  ],
  formula: '',
  several: true,
);

const _mac = TargetPlatformVariant({.macOS});

void main() {
  final kit = CoreKit(statusBar: true);
  late TestGesture mouse;

  final bar = find.byKey(const Key('row picks'));
  final sheet = find.byKey(const Key('row picks sheet'));
  Finder cell(String row, [String field = 'name']) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));
  Finder box(String row) => find.byKey(ValueKey('pick ${kit.id(row)}'));
  Finder card(String name) => find.ancestor(
    of: find.text(name),
    matching: find.byKey(const Key('board card')),
  );
  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );

  String table() => kit.views.single.block;
  BridgeCell? held(String row, String field) => kit.core
      .rowsOf(table())
      .firstWhere((known) => known.id == kit.id(row))
      .cells
      .where((cell) => cell.field == kit.id(field))
      .firstOrNull
      ?.value;
  String? category(String row) => kit.nameOf(held(row, 'category')?.text);
  List<String?> order() => [
    for (final row in kit.core.rowsOf(table())) kit.nameOf(row.id),
  ];

  Future<void> hover(WidgetTester tester, Finder at) async {
    await mouse.moveTo(tester.getCenter(at));
    await tester.pumpAndSettle();
  }

  Future<void> show(
    WidgetTester tester, {
    int more = 0,
    BridgeLayout? layout,
    List<BridgeField> fields = expenseFields,
  }) async {
    await kit.show(tester, [
      TablePart([
        ...expenseRows,
        for (var number = 4; number < 4 + more; number++) namedRow(number),
      ], fields: fields),
    ]);
    if (layout != null) {
      final view = kit.views.single;
      kit.change(
        mutation(
          .setTabLayout,
          page: kit.page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: layout,
        ),
      );
      await tester.pumpAndSettle();
    }
    mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
  }

  Future<void> tick(WidgetTester tester, String row) async {
    await hover(tester, cell(row));
    await tap(tester, box(row));
  }

  Future<void> shifted(WidgetTester tester, Future<void> Function() run) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await run();
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
  }

  Future<void> setTo(WidgetTester tester, String field, String value) async {
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id(field)}')));
    await tap(tester, find.byKey(ValueKey('set value ${kit.id(value)}')));
  }

  testWidgets('ticking rows with the mouse puts their actions where the '
      'setup was, and a cell, esc or ✕ ends it', (tester) async {
    await show(tester);
    expectNone(box('r1'));
    await hover(tester, cell('r1'));
    expectOne(box('r1'));
    expectNone(box('r2'));
    await tap(tester, box('r1'));
    expectOne(inside(bar, find.text('1 selected')));
    expect(
      tester.getTopRight(find.byKey(const Key('end selection'))).dx,
      tester.getTopRight(bar).dx,
    );
    expectNone(find.byKey(const Key('table sort')));
    expectOne(box('r3'));

    await shifted(tester, () => tap(tester, box('r3')));
    expectOne(find.text('3 selected'));
    await tap(tester, box('r2'));
    expectOne(find.text('2 selected'));

    await key(tester, .escape);
    expectNone(bar);
    expectOne(find.byKey(const Key('table sort')));

    await tick(tester, 'r2');
    await tap(tester, cell('r1'));
    expectNone(bar);

    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('end selection')));
    expectNone(bar);
  }, variant: _mac);

  testWidgets('the header ticks every row, also those not on screen, and at '
      'most 1,000', (tester) async {
    await show(tester, more: 1000);
    await tick(tester, 'r1');
    final all = find.byKey(const Key('pick all'));
    await tap(tester, all);
    expectOne(find.text('1,000 of 1,003 selected'));
    await tap(tester, all);
    expectNone(bar);
  }, variant: _mac);

  testWidgets('the keyboard ticks the row of the selected cell, extends and '
      'takes all', (tester) async {
    await show(tester);
    await tap(tester, cell('r1'));
    await shifted(tester, () => tester.sendKeyEvent(.space));
    expectOne(find.text('1 selected'));
    await shifted(tester, () => tester.sendKeyEvent(.arrowDown));
    expectOne(find.text('2 selected'));
    await shifted(tester, () => tester.sendKeyEvent(.arrowUp));
    expectOne(find.text('1 selected'));
    await chord(tester, .metaLeft, .keyA);
    expectOne(find.text('3 selected'));
    await key(tester, .tab);
    await key(tester, .enter);
    expectOne(find.byKey(const Key('set field menu')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('date')}')));
    await key(tester, .tab);
    expectNone(find.byKey(ValueKey('value menu ${kit.id('date')}')));
    expectOne(find.text('3 selected'));
    await tap(tester, cell('r2'));
    await shifted(tester, () => tester.sendKeyEvent(.space));
    expectOne(find.text('1 selected'));
    await key(tester, .tab);
    await key(tester, .escape);
    expectNone(bar);
    await key(tester, .enter);
    expectOne(find.byKey(const Key('cell editor')));
  }, variant: _mac);

  testWidgets('＋ beside a row adds one below, with ⌥ above', (tester) async {
    await show(tester);
    final insert = find.byKey(const Key('insert row'));
    List<String?> now() => [
      for (final row in kit.core.rowsOf(table())) kit.nameOf(row.id) ?? 'new',
    ];
    await hover(tester, cell('r2'));
    await tap(tester, insert);
    expect(now().take(3), ['r1', 'r2', isNot('r3')]);
    await key(tester, .escape);
    await hover(tester, cell('r1'));
    await tester.sendKeyDownEvent(.altLeft);
    await tap(tester, insert);
    await tester.sendKeyUpEvent(.altLeft);
    expect(now().take(2), [isNot('r1'), 'r1']);
  }, variant: _mac);

  testWidgets('one change to selected rows is read once', (tester) async {
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    int reads(String of) => kit.core.called(of).length;
    final before = (reads('held_in_rows'), reads('row_ids'));
    kit.change(
      mutation(
        .setCell,
        block: table(),
        row: kit.id('r1'),
        field: kit.id('name'),
        cell: textValue(.text, 'Bread'),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      (reads('held_in_rows'), reads('row_ids')),
      (before.$1 + 1, before.$2 + 1),
    );
  }, variant: _mac);

  testWidgets('Set field shows what the rows hold and changes all of them in '
      'one step that Undo takes back', (tester) async {
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tick(tester, 'r3');
    await tap(tester, find.byKey(const Key('set field')));
    final fields = find.byKey(const Key('set field menu'));
    expectOne(inside(fields, find.text('2 values')).first);
    expectOne(
      find.descendant(
        of: find.byKey(ValueKey('set field ${kit.id('category')}')),
        matching: find.text('2 values'),
      ),
    );
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('category')}')));
    expectOne(find.text('Category for 3 rows'));
    await tap(tester, find.byKey(ValueKey('set value ${kit.id('food')}')));
    expect(
      [for (final row in order()) category(row!)],
      ['food', 'food', 'food'],
    );
    expectOne(find.text('Set Category to Food on 3 rows'));
    expectOne(find.text('3 selected'));

    await tap(tester, find.byKey(const Key('status undo')));
    expect(
      [for (final row in order()) category(row!)],
      ['food', 'home', 'home'],
    );
  }, variant: _mac);

  testWidgets('a number and a cleared value are written to every row', (
    tester,
  ) async {
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('amount')}')));
    final typed = find.byKey(const Key('set value'));
    await tester.enterText(typed, 'many');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.text('“many” is no number.'));
    await tester.enterText(typed, '12');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(
      [held('r1', 'amount')?.number, held('r2', 'amount')?.number],
      [12, 12],
    );
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('category')}')));
    await tap(tester, find.byKey(const Key('clear value')));
    expect(
      [category('r1'), category('r2'), category('r3')],
      [null, null, 'home'],
    );
    expectOne(find.text('Cleared Category on 2 rows'));
  }, variant: _mac);

  testWidgets('a field with several values offers to add and to remove', (
    tester,
  ) async {
    await show(tester, fields: [...expenseFields, _tags]);
    List<String?> tags(String row) => [
      for (final id in heldValues(held(row, 'tags'))) kit.nameOf(id),
    ];
    await tick(tester, 'r1');
    await setTo(tester, 'tags', 'web');
    expect(tags('r1'), ['web']);
    await key(tester, .escape);
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('tags')}')));
    final web = find.byKey(ValueKey('set value ${kit.id('web')}'));
    await tap(tester, web);
    expect(
      [tags('r1'), tags('r2')],
      [
        ['web'],
        ['web'],
      ],
    );
    await tap(tester, web);
    expect([tags('r1'), tags('r2')], [<String>[], <String>[]]);
  }, variant: _mac);

  testWidgets('rows that leave the View leave the selection', (tester) async {
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    kit.change(mutation(.removeRow, block: table(), row: kit.id('r1')));
    await tester.pumpAndSettle();
    expectOne(find.text('1 selected'));
    kit.change(mutation(.removeRow, block: table(), row: kit.id('r2')));
    await tester.pumpAndSettle();
    expectNone(bar);
  }, variant: _mac);

  testWidgets('Delete asks once when a row has a Page and names how many', (
    tester,
  ) async {
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('delete picked')));
    expectNone(find.byType(Dialog));
    expect(order(), ['r3']);
    expectNone(bar);
    await tap(tester, find.byKey(const Key('status undo')));
    expect(order(), ['r1', 'r2', 'r3']);

    final written = kit.core
        .ask(.rowPage, block: table(), row: kit.id('r1'))
        .rowPage!
        .page;
    kit.change(mutation(.addSection, page: written, text: 'Bread'));
    await tester.pumpAndSettle();
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('delete picked')));
    expectOne(find.text('1 of them has a Page, which goes with it.'));
    await key(tester, .escape);
    expect(order(), ['r1', 'r2', 'r3']);
    expectOne(bar);
  }, variant: _mac);

  Future<void> setTab(
    WidgetTester tester,
    BridgeMutationKind kind, {
    BridgeLayout layout = .table,
    String? field,
    List<BridgeFilter> filters = const [],
  }) async {
    final view = kit.views.first;
    kit.change(
      mutation(
        kind,
        page: kit.page,
        view: view.id,
        tab: view.tabs.first.id,
        layout: layout,
        field: field,
        filters: filters,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> showOnly(WidgetTester tester, String category) => setTab(
    tester,
    .setTabFilter,
    filters: [
      BridgeFilter(
        field: kit.id('category'),
        matches: .is_,
        value: textValue(.select, kit.id(category)),
      ),
    ],
  );

  testWidgets('a row the View hides while the question is open stays', (
    tester,
  ) async {
    await show(tester);
    final written = kit.core
        .ask(.rowPage, block: table(), row: kit.id('r1'))
        .rowPage!
        .page;
    kit.change(mutation(.addSection, page: written, text: 'Bread'));
    await tester.pumpAndSettle();
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('delete picked')));
    await showOnly(tester, 'home');
    await tap(tester, find.text('Delete 2 rows'));
    expect(order(), ['r1', 'r3']);
    expectOne(
      find.text(
        'Deleted 1 row. 1 row left the View in the meantime and stayed as it '
        'was',
      ),
    );
  }, variant: _mac);

  testWidgets('a Table that was a Board selects only the rows it shows', (
    tester,
  ) async {
    await show(tester, layout: .board);
    await setTab(tester, .setTabLayout, layout: .table);
    await showOnly(tester, 'home');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('pick all')));
    expectOne(find.text('2 selected'));
    await tap(tester, find.byKey(const Key('delete picked')));
    expect(order(), ['r1']);
  }, variant: _mac);

  testWidgets('nothing of a Table that is gone is asked to finish', (
    tester,
  ) async {
    await kit.show(tester, [TextPart('Notes')]);
    final before = kit.workspace.finishing.length;
    await kit.add([TablePart(expenseRows)]);
    await tester.pumpAndSettle();
    expectOne(find.byType(TableBlock));
    kit.change(
      mutation(
        .removeView,
        page: kit.page,
        view: kit.views.firstWhere((view) => view.tabs.isNotEmpty).id,
      ),
    );
    await tester.pumpAndSettle();
    expectNone(find.byType(TableBlock));
    expect(kit.workspace.finishing.length, before);
  }, variant: _mac);

  testWidgets('while rows are selected no key reaches a cell, ⌫ deletes them '
      'and esc gives the cell back', (tester) async {
    await show(tester);
    await tap(tester, cell('r3'));
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tester.sendKeyEvent(.keyX, character: 'x');
    await key(tester, .space);
    await key(tester, .enter);
    await chord(tester, .metaLeft, .keyX);
    await chord(tester, .metaLeft, .keyV);
    expectNone(find.byKey(const Key('cell editor')));
    expectNone(find.byKey(const Key('row popover')));
    expect(held('r3', 'name')?.text, 'Rent');
    expectOne(find.text('2 selected'));

    await key(tester, .backspace);
    expect(order(), ['r3']);
    expect(held('r3', 'name')?.text, 'Rent');
    expectNone(bar);
    await key(tester, .escape);
    await tap(tester, cell('r3'));
    await shifted(tester, () => tester.sendKeyEvent(.space));
    expectOne(find.text('1 selected'));
    await key(tester, .escape);
    expectNone(bar);
    await key(tester, .enter);
    expectOne(find.byKey(const Key('cell editor')));
  }, variant: _mac);

  testWidgets('⌫ on a selected card deletes all selected cards', (
    tester,
  ) async {
    await show(tester, layout: .board);
    await hover(tester, card('Electricity'));
    await tap(tester, box('r2'));
    await tap(tester, box('r3'));
    await tester.sendKeyEvent(.keyX, character: 'x');
    await key(tester, .space);
    expectOne(find.text('2 selected'));
    await key(tester, .delete);
    expect(order(), ['r1']);
  }, variant: _mac);

  testWidgets('selecting rows in one Table ends the selection in another', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart([for (var row = 1; row <= 2; row++) namedRow(row)]),
      TablePart([for (var row = 5; row <= 6; row++) namedRow(row)]),
    ]);
    mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await tick(tester, 'r1');
    await hover(tester, find.text('Row 5'));
    await tap(tester, box('r5'));
    expectOne(bar);
    expectOne(find.text('1 selected'));
    expectNone(box('r1'));
    await tick(tester, 'r1');
    expectOne(bar);
    expectNone(box('r5'));
  }, variant: _mac);

  testWidgets('a selection that ended does not come back from a slow read', (
    tester,
  ) async {
    await show(tester);
    Future<void> endedWhile(Future<void> Function() reads) async {
      await tick(tester, 'r1');
      final slow = kit.core.holds['row_ids'] = Completer<void>();
      await reads();
      await key(tester, .escape);
      expectNone(bar);
      kit.core.holds.clear();
      slow.complete();
      await tester.pumpAndSettle();
      expectNone(bar);
    }

    await endedWhile(() => chord(tester, .metaLeft, .keyA));
    await endedWhile(() => shifted(tester, () => tester.tap(box('r3'))));
  }, variant: _mac);

  testWidgets('values ticked one right after the other are all written', (
    tester,
  ) async {
    await show(tester, fields: [...expenseFields, _tags]);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('tags')}')));
    final slow = kit.core.holds['edit_rows'] = Completer<void>();
    await tap(tester, find.byKey(ValueKey('set value ${kit.id('web')}')));
    await tap(tester, find.byKey(ValueKey('set value ${kit.id('app')}')));
    kit.core.holds.clear();
    slow.complete();
    await tester.pumpAndSettle();
    for (final row in ['r1', 'r2']) {
      expect(
        [for (final id in heldValues(held(row, 'tags'))) kit.nameOf(id)],
        ['web', 'app'],
      );
    }
  }, variant: _mac);

  testWidgets('the header box counts a row in two groups once', (tester) async {
    await show(tester, fields: [...expenseFields, _tags]);
    kit.change(
      mutation(
        .setCell,
        block: table(),
        row: kit.id('r1'),
        field: kit.id('tags'),
        cell: optionsValue([kit.id('web'), kit.id('app')]),
      ),
    );
    await setTab(tester, .setTabGroup, field: kit.id('tags'));
    final all = find.byKey(const Key('pick all'));
    await hover(tester, cell('r2'));
    await tap(tester, box('r2'));
    expect(tester.widget<PickBox>(all).ticked, isNull);
    await tap(tester, all);
    expectOne(find.text('3 selected'));
    expect(tester.widget<PickBox>(all).ticked, isTrue);
    await tap(tester, all);
    expectNone(bar);
  }, variant: _mac);

  testWidgets('a picked card carries all picked cards into a column in one '
      'step', (tester) async {
    await show(tester, layout: .board);
    await hover(tester, card('Electricity'));
    await tap(tester, box('r2'));
    await tap(tester, box('r3'));
    expectOne(find.text('2 selected'));

    final from = tester.getCenter(card('Rent'));
    final to = tester.getCenter(column('Food'));
    final drag = await tester.startGesture(from);
    await drag.moveBy(const Offset(-30, 0));
    await tester.pump();
    await drag.moveTo(to);
    await tester.pump();
    expect(
      inside(find.byKey(const Key('carried rows')), find.text('2')),
      findsOneWidget,
    );
    await drag.up();
    await tester.pumpAndSettle();
    expect(
      [category('r1'), category('r2'), category('r3')],
      ['food', 'food', 'food'],
    );
    expectOne(find.text('Moved 2 rows to Food'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect([category('r2'), category('r3')], ['home', 'home']);
  }, variant: _mac);

  testWidgets('moving many rows asks before any agent starts there', (
    tester,
  ) async {
    await show(tester, more: 4);
    final area = kit.core.areas.first.id;
    final archive = kit
        .change(mutation(.createTable, area: area, text: 'Archive'))
        .block!;
    final automation = kit
        .change(
          mutation(
            .createAutomation,
            automationSetup: BridgeAutomationSetup(
              name: 'Look after it',
              trigger: BridgeTrigger(kind: .rowAdded, table: archive),
              conditions: const [],
              steps: [
                BridgeStep(kind: .assign, cells: const [], assign: assignOf()),
              ],
            ),
          ),
        )
        .automation!;
    kit.change(mutation(.setAutomationOn, automation: automation, on: true));
    await tester.pumpAndSettle();
    List<BridgeStart> starts() => kit.core.now((bridge) => bridge.starts());
    await hover(tester, cell('r2'));
    await tap(tester, box('r2'));
    await tap(tester, find.byKey(const Key('pick all')));
    await tap(tester, find.byKey(const Key('move picked')));
    await tap(tester, find.byKey(Key('move to $archive')));
    await tap(
      tester,
      inside(find.byKey(const Key('move rows')), find.text('Move')),
    );
    expectOne(find.text('Assign 7 rows at once?'));
    expectOne(find.textContaining('This reaches 7 rows of Archive.'));
    expect(kit.core.rowsOf(archive), isEmpty);
    expect(starts(), isEmpty);
    kit.change(
      mutation(
        .setCell,
        block: table(),
        row: kit.id('r1'),
        field: kit.id('name'),
        cell: textValue(.text, 'Replacement'),
      ),
    );
    await tap(tester, find.text('Assign the first 5'));
    expectOne(find.textContaining('Replacement\nElectricity'));
    expect(starts(), isEmpty);
    await tap(tester, find.text('Assign the first 5'));
    expectOne(find.text('Moved 7 rows to Archive'));
    expect(kit.core.rowsOf(archive), hasLength(7));
    expect(starts(), hasLength(5));
    expect(kit.core.rowsOf(table()), isEmpty);
  }, variant: _mac);

  testWidgets('cards tick with ⇧ over a column and with the keyboard, and a '
      'click still opens one', (tester) async {
    await show(tester, layout: .board);
    await hover(tester, card('Electricity'));
    await tap(tester, box('r2'));
    await shifted(tester, () => tap(tester, box('r3')));
    expectOne(find.text('2 selected'));
    await key(tester, .escape);
    expectNone(bar);
    await shifted(tester, () => tester.sendKeyEvent(.space));
    expectOne(find.text('1 selected'));
    await shifted(tester, () => tester.sendKeyEvent(.arrowUp));
    expectOne(find.text('2 selected'));
    await tap(tester, card('Groceries'));
    expectOne(find.byKey(const Key('row popover')));
  }, variant: _mac);

  testWidgets('at 360 px a long press offers Select, a tap ticks and the '
      'actions stand at the bottom', (tester) async {
    await show(tester);
    await tester.binding.setSurfaceSize(const Size(360, 780));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: WorkspacePage(
            state: kit.workspace,
            open: kit.workspace.open.value!,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.longPress(cell('r1'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Select'));
    expectOne(inside(bar, find.text('1 selected')));
    await tester.tapAt(tester.getCenter(cell('r2')));
    await tester.pumpAndSettle();
    expectOne(find.text('2 selected'));
    expect(tester.getBottomLeft(sheet).dy, greaterThan(700));
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('category')}')));
    final home = find.byKey(ValueKey('set value ${kit.id('home')}'));
    expect(tester.getSize(home).height, greaterThanOrEqualTo(44));
    await tap(tester, home);
    expect([category('r1'), category('r2')], ['home', 'home']);
    await tap(tester, find.byKey(const Key('pick all shown')));
    expectOne(find.text('3 selected'));
    await tap(tester, find.byKey(const Key('more for picked')).last);
    expectOne(find.byKey(const Key('delete picked')));
    expect(tester.takeException(), isNull);
  }, variant: TargetPlatformVariant.only(.iOS));

  testWidgets('on touch a card is selected from its long press', (
    tester,
  ) async {
    await show(tester, layout: .board);
    await tester.longPress(card('Rent'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Select'));
    await tap(tester, card('Electricity'));
    expectOne(find.text('2 selected'));
    expectNone(find.byKey(const Key('row popover')));
  }, variant: TargetPlatformVariant.only(.iOS));

  testWidgets('a screen reader hears how many rows are selected', (
    tester,
  ) async {
    final heard = heardAnnouncements();
    final semantics = tester.ensureSemantics();
    await show(tester);
    await tick(tester, 'r1');
    await tick(tester, 'r2');
    await tester.pump(const Duration(seconds: 1));
    expect(heard, contains('2 rows selected'));
    semantics.dispose();
  }, variant: _mac);
}
