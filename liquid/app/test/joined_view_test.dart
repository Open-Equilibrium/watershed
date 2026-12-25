import 'dart:async';

import 'dart:math' hide Rectangle;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/joined.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/joined_data.dart';
import 'package:liquid/src/workspace/new_row_entry.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

BridgeField field(
  String id,
  String name,
  BridgeFieldKind kind, [
  List<(String, String)> options = const [],
]) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: [
    for (final (at, (id, name)) in options.indexed)
      BridgeOption(id: id, name: name, color: at),
  ],
  formula: '',
);

BridgeRow row(String id, Map<String, BridgeCell> cells) => BridgeRow(
  id: id,
  cells: [
    for (final MapEntry(key: field, value: cell) in cells.entries)
      BridgeFieldCell(field: field, value: cell),
  ],
  computed: const [],
);

BridgeCell text(String text) => cell(.text, text: text);
BridgeCell pick(String option) => cell(.select, text: option);

final ticketFields = [
  field('subject', 'Subject', .text),
  field('state', 'Status', .select, [('open', 'Open'), ('done', 'Done')]),
  field('owner', 'Owner', .text),
  field('points', 'Size', .number),
];

final requestFields = [
  field('title', 'Title', .text),
  field('progress', 'Status', .select, [
    ('todo', 'Open'),
    ('waiting', 'Waiting'),
  ]),
  field('size', 'Size', .text),
];

class NewLine(final WidgetTester tester, final CoreKit kit) {
  final _typed = find.byKey(const Key('new row title'));

  bool get isOpen => _typed.evaluate().isNotEmpty;
  String get title => tester.widget<TextField>(_typed).controller!.text;
  String get table => tester
      .widget<Text>(
        inside(find.byKey(const Key('new row table')), find.byType(Text)),
      )
      .data!;
  List<(String, String)> get added => [
    for (final row in kit.applied(.addViewRow))
      (row.cells.single.value.text!, row.block!),
  ];

  Future<void> open(String table) async {
    await tap(tester, find.text('New'));
    final offered = find.byKey(Key('new in $table'));
    if (offered.evaluate().isNotEmpty) await tap(tester, offered);
  }

  void hold() => kit.core
    ..gatedKinds = {.addViewRow}
    ..gate = Completer();

  Future<void> answer({required bool refused}) async {
    final asked = kit.core.gate!;
    kit.core.refuseKinds = {if (refused) .addViewRow};
    hold();
    asked.complete();
    await tester.pumpAndSettle();
  }

  Future<void> type(String title) async {
    await tester.enterText(_typed, title);
    await tester.pumpAndSettle();
  }

  Future<void> enter() => key(tester, .enter);

  Future<void> choose(String table) async {
    await tap(tester, find.byKey(const Key('new row table')));
    await tap(tester, find.byKey(Key('new in $table')));
  }

  Future<void> leave() async {
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
  }
}

void main() {
  final kit = CoreKit();
  late String tickets;
  late String requests;

  BridgeView view() => kit.views.first;

  BridgeJoinedTables joined() => kit.core
      .now(
        (bridge) => bridge.query(
          query: query(.joinedTables, page: kit.page, view: view().id),
        ),
      )
      .joined!;

  BridgeJoinedColumn columnOf(String name) =>
      joined().columns.firstWhere((column) => column.field.name == name);

  String columnId(String name) => columnOf(name).field.id;

  String valueId(String column, String name) =>
      columnOf(column).field.options
          .firstWhere((option) => option.name == name)
          .id;

  BridgeCell? held(String table, String row, String field) => kit.core
      .rowsOf(table)
      .firstWhere((kept) => kept.id == kit.id(row))
      .cells
      .where((cell) => cell.field == field)
      .firstOrNull
      ?.value;

  BridgeApplied change(
    BridgeMutationKind kind, {
    List<String> tables = const [],
    String? column,
    BridgeLayout layout = .table,
    String? field,
    List<BridgeFilter> filters = const [],
    bool on = false,
    bool tab = false,
  }) => kit.change(
    mutation(
      kind,
      page: kit.page,
      view: view().id,
      tab: tab ? view().tabs.first.id : null,
      tables: tables,
      column: column,
      layout: layout,
      field: field,
      filters: filters,
      on: on,
    ),
  );

  Future<void> showBoth(
    WidgetTester tester, {
    BridgeLayout layout = .table,
    bool both = true,
    List<BridgeField>? firstFields,
    List<BridgeField>? secondFields,
    bool numbered = false,
  }) async {
    BridgeField ids(String id, String prefix) => BridgeField(
      id: id,
      name: 'ID',
      kind: .id,
      options: const [],
      formula: '',
      prefix: prefix,
    );
    TablePart table(
      String name,
      BridgeField numbers,
      List<BridgeField> fields,
      Map<String, Map<String, BridgeCell>> rows,
    ) => TablePart(
      name: name,
      fields: [if (numbered) numbers, ...fields],
      [
        for (final MapEntry(key: id, value: cells) in rows.entries)
          row(id, {
            for (final MapEntry(key: field, value: cell) in cells.entries)
              if (fields.any((shown) => shown.id == field)) field: cell,
          }),
      ],
    );
    await kit.show(tester, [
      table('Tickets', ids('ticket id', 'APP'), firstFields ?? ticketFields, {
        't1': {
          'subject': text('Login fails'),
          'state': pick('open'),
          'points': cell(.number, number: 5),
        },
        't2': {
          'subject': text('Slow start'),
          'state': pick('done'),
          'owner': text('Ada'),
        },
      }),
      table(
        'Requests',
        ids('request id', 'REQ'),
        secondFields ?? requestFields,
        {
          'q1': {
            'title': text('Refund'),
            'progress': pick('todo'),
            'size': text('3'),
          },
          'q2': {
            'title': text('Dark mode'),
            'progress': pick('waiting'),
            'size': text('large'),
          },
        },
      ),
    ]);
    [tickets, requests] = [for (final view in kit.views) view.block];
    kit.change(mutation(.removeView, page: kit.page, view: kit.views[1].id));
    if (both) {
      change(.setViewTables, tables: [tickets, requests]);
    }
    if (layout != .table) {
      change(.setTabLayout, layout: layout, tab: true);
    }
    await tester.pumpAndSettle();
  }

  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );

  Finder card(String name) => find.ancestor(
    of: find.text(name),
    matching: find.byKey(const Key('board card')),
  );

  Finder cellOf(String table, String row, String field) =>
      find.byKey(ValueKey('cell $table/${kit.id(row)} ${columnId(field)}'));

  Finder header(String name) =>
      inside(find.byKey(const Key('table columns')), find.text(name));

  Future<void> openColumn(WidgetTester tester, String name) => tap(
    tester,
    inside(
      find.ancestor(of: header(name), matching: find.byType(Row)).first,
      find.byKey(const Key('column menu')),
    ),
  );

  Finder menuRow(String label) =>
      inside(find.byKey(const Key('table field menu')), find.text(label));

  Future<void> openFields(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('table fields')));
    final fields = find.text('Fields of the Tables…');
    if (fields.evaluate().isNotEmpty) await tap(tester, fields);
  }

  testWidgets('Tables… joins a second Table: rows of both, a Table column and '
      'the fields of the first', (tester) async {
    await showBoth(tester, both: false);
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.byKey(Key('choose $requests')));
    expectOne(find.textContaining('2 fields joined.'));
    await tap(tester, find.text('Show 4 rows'));
    final set = kit.applied(.setViewTables).single;
    expect(set.tables, [tickets, requests]);
    for (final name in ['Login fails', 'Slow start', 'Refund', 'Dark mode']) {
      expectOne(find.text(name));
    }
    expect(kit.inTable(find.text('Requests')), findsNWidgets(2));
    expect(find.text('Owner'), findsWidgets);
    expect(find.textContaining('Some Tables'), findsNothing);
    expect(view().tables, [tickets, requests]);
  });

  testWidgets('a value typed into a row goes to the field of its own '
      'Table', (tester) async {
    await showBoth(tester);
    await tester.tap(cellOf(requests, 'q1', 'Subject'));
    await tester.pump();
    await tester.tap(cellOf(requests, 'q1', 'Subject'));
    await tester.pumpAndSettle();
    await tester.enterText(
      inside(find.byKey(const Key('table rows')), find.byType(EditableText)),
      'Refund now',
    );
    await key(tester, .enter);
    final set = kit.applied(.setCell).single;
    expect(
      (set.block, set.row, set.field),
      (requests, kit.id('q1'), kit.id('title')),
    );
    expectOne(find.text('Refund now'));
  });

  testWidgets('rows with an ID keep their title first, show the ID of their '
      'own Table and are opened from it', (tester) async {
    await showBoth(tester, numbered: true);
    double left(Finder at) => tester.getTopLeft(at).dx;
    expect(left(header('Subject')), lessThan(left(header('ID'))));
    for (final (table, row, title, shown) in [
      (tickets, 't2', 'Slow start', 'APP-2'),
      (requests, 'q2', 'Dark mode', 'REQ-2'),
    ]) {
      expectOne(inside(cellOf(table, row, 'Subject'), find.text(title)));
      expectOne(inside(cellOf(table, row, 'ID'), find.text(shown)));
    }

    await tap(tester, cellOf(requests, 'q1', 'ID'));
    final before = kit.core.applied.length;
    await tester.sendKeyEvent(.digit4, character: '4');
    await key(tester, .backspace);
    expect(kit.core.applied.length, before);
    await key(tester, .space);
    final title = find.byKey(const Key('page-title'));
    expect(tester.widget<TextField>(title).controller!.text, 'Refund');
  });

  testWidgets('a filter by ID keeps New for every Table and gives the new row '
      'no ID', (tester) async {
    await showBoth(tester, numbered: true);
    change(
      .setTabFilter,
      tab: true,
      filters: [
        BridgeFilter(
          field: columnId('ID'),
          matches: .contains,
          value: text('REQ'),
        ),
      ],
    );
    await tester.pumpAndSettle();
    expectNone(find.text('Login fails'));
    expectOne(find.textContaining('ID contains REQ'));
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $tickets')));
    final typed = find.byKey(const Key('new row title'));
    expect(tester.widget<TextField>(typed).decoration!.hintText, 'Subject');
    await tester.enterText(typed, 'Export to PDF');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect(
      (added.block, added.cells.single.field),
      (tickets, kit.id('subject')),
    );
  });

  testWidgets('a cell whose Table lacks the field says so and adds the field '
      'there', (tester) async {
    await showBoth(tester);
    final owner = columnId('Owner');
    await tap(tester, cellOf(requests, 'q1', 'Owner'));
    expect(kit.applied(.setCell), isEmpty);
    expectOne(find.text('Requests has no field “Owner”.'));
    await tap(tester, find.text('Add “Owner” to Requests'));
    final added = kit.applied(.addColumn).single;
    expect(added.tables, [requests]);
    expect((added.text, added.column), ('Owner', owner));
    expectNone(find.text('Requests has no field “Owner”.'));
  });

  testWidgets('New asks for the Table once, adds there and keeps the line '
      'open', (tester) async {
    await showBoth(tester);
    await tap(tester, find.text('New'));
    expectOne(find.byKey(const Key('new row tables')));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(
      find.byKey(const Key('new row title')),
      'Export to PDF',
    );
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect((added.block, added.last), (requests, true));
    expect(added.cells.single.value.text, 'Export to PDF');
    expectOne(find.text('Export to PDF'));
    expectOne(find.byKey(const Key('new row')));
    await key(tester, .escape);
    await tap(tester, find.text('New'));
    expectNone(find.byKey(const Key('new row tables')));
    expectOne(
      inside(find.byKey(const Key('new row table')), find.text('Requests')),
    );
  });

  testWidgets('a filter only one Table can meet names that Table at New and '
      'fills its value', (tester) async {
    await showBoth(tester);
    change(
      .setTabFilter,
      tab: true,
      filters: [
        BridgeFilter(
          field: columnId('Status'),
          matches: .is_,
          value: pick(valueId('Status', 'Waiting')),
        ),
      ],
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Dark mode'));
    expectNone(find.text('Refund'));
    await tap(tester, find.text('New in Requests'));
    await tester.enterText(
      find.byKey(const Key('new row title')),
      'Export to PDF',
    );
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect(
      {for (final cell in added.cells) cell.field: cell.value.text},
      {kit.id('progress'): kit.id('waiting'), kit.id('title'): 'Export to PDF'},
    );
  });

  testWidgets('a column without an order offers no sorting', (tester) async {
    await showBoth(
      tester,
      firstFields: [
        ticketFields.first,
        field('receipt', 'Receipt', .file),
        ...ticketFields.skip(1),
      ],
      secondFields: [...requestFields, field('proof', 'Receipt', .file)],
    );
    await openColumn(tester, 'Status');
    expectOne(find.text('Sort ascending'));
    await key(tester, .escape);
    await openColumn(tester, 'Receipt');
    expectOne(find.text('Select column'));
    expectNone(find.text('Sort ascending'));
    expectNone(find.text('Sort descending'));
  });

  testWidgets('a row moves onto one whose computed number failed and keeps '
      'its value', (tester) async {
    const share = BridgeField(
      id: 'share',
      name: 'Share',
      kind: .formula,
      options: [],
      formula: '1 / {points}',
    );
    await showBoth(
      tester,
      firstFields: [...ticketFields, share],
      secondFields: [...requestFields, field('part', 'Share', .number)],
    );
    expect(columnOf('Share').field.kind, BridgeFieldKind.number);
    change(.setTabGroup, field: columnId('Share'), tab: true);
    await tester.pumpAndSettle();
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(cellOf(requests, 'q1', 'Subject')),
    );
    await tester.pumpAndSettle();
    final grip = find.byKey(const Key('row menu button'));
    await tester.timedDrag(
      grip,
      tester.getCenter(cellOf(tickets, 't2', 'Subject')) -
          tester.getCenter(grip),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(.moveViewRow).single;
    expect((moved.row, moved.field), (kit.id('q1'), null));
  });

  const effort = BridgeField(
    id: 'effort',
    name: 'Effort',
    kind: .formula,
    options: [],
    formula: 'IF({points} > 4, "big", "")',
  );

  testWidgets('a Board by a Formula offers New only where a new row stands', (
    tester,
  ) async {
    await showBoth(
      tester,
      layout: .board,
      firstFields: [...ticketFields, effort],
    );
    change(.setTabGroup, field: columnId('Effort'), tab: true);
    await tester.pumpAndSettle();
    expectOne(inside(column('big'), card('Login fails')));
    expectNone(inside(column('big'), find.byType(NewRowButton)));
    final rest = column('No Effort');
    expectOne(inside(rest, card('Slow start')));
    expectOne(inside(rest, card('Refund')));
    await tap(tester, inside(rest, find.text('New in Requests')));
    await tester.enterText(find.byKey(const Key('new row title')), 'Export');
    await key(tester, .enter);
    expect(kit.applied(.addViewRow).single.block, requests);
    expectOne(inside(rest, card('Export')));
  });

  testWidgets('a filter by a Formula keeps New for the Tables that have it', (
    tester,
  ) async {
    await showBoth(
      tester,
      layout: .board,
      firstFields: [...ticketFields, effort],
    );
    change(
      .setTabFilter,
      tab: true,
      filters: [
        BridgeFilter(
          field: columnId('Effort'),
          matches: .contains,
          value: text('big'),
        ),
      ],
    );
    await tester.pumpAndSettle();
    await tap(tester, inside(column('Open'), find.text('New in Tickets')));
    await tester.enterText(find.byKey(const Key('new row title')), 'Export');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect(added.block, tickets);
    expect(added.cells.map((cell) => kit.nameOf(cell.field)).toSet(), {
      'state',
      'subject',
    });
  });

  testWidgets('a new row of joined Tables gets the day that every filter of '
      'the field takes', (tester) async {
    final due = field('due', 'Due', .date);
    await showBoth(
      tester,
      firstFields: [...ticketFields, due],
      secondFields: [...requestFields, field('until', 'Due', .date)],
    );
    BridgeFilter moving(BridgeMovingDate date) =>
        BridgeFilter(field: columnId('Due'), matches: .moving, moving: date);
    change(
      .setTabFilter,
      tab: true,
      filters: [moving(.nextSevenDays), moving(.tomorrow)],
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(
      find.byKey(const Key('new row title')),
      'Export to PDF',
    );
    await key(tester, .enter);
    final now = DateTime.now();
    final added = kit.applied(.addViewRow).single;
    expect(
      {for (final cell in added.cells) cell.field: cell.value.text},
      {
        kit.id('until'): DateFormat('yyyy-MM-dd')
            .format(DateTime(now.year, now.month, now.day + 1)),
        kit.id('title'): 'Export to PDF',
      },
    );
  });

  testWidgets('a card dropped on a value takes the option of its own '
      'Table', (tester) async {
    await showBoth(tester, layout: .board);
    expectOne(inside(card('Refund'), find.text('Requests')));
    await tester.timedDrag(
      card('Dark mode'),
      tester.getCenter(column('Open')) - tester.getCenter(card('Dark mode')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(held(requests, 'q2', kit.id('progress'))?.text, kit.id('todo'));
    expectOne(inside(column('Open'), find.text('Dark mode')));
  });

  testWidgets('a card over a value its Table lacks says why and stays where '
      'it was', (tester) async {
    await showBoth(tester, layout: .board);
    final drag = await tester.startGesture(tester.getCenter(card('Refund')));
    await drag.moveBy(const Offset(12, 0));
    await drag.moveTo(tester.getCenter(column('Done')));
    await tester.pump();
    await drag.moveBy(const Offset(4, 4));
    await tester.pump();
    expectOne(find.text('Requests has no “Done”'));
    await drag.up();
    await tester.pumpAndSettle();
    expect(kit.applied(.setCell), isEmpty);
    expect(kit.applied(.moveViewRow), isEmpty);
    expectOne(inside(column('Open'), find.text('Refund')));
  });

  testWidgets('a Table of several values joins one of one value: a card stands '
      'in each column and a drag changes the value it came from', (
    tester,
  ) async {
    await showBoth(
      tester,
      layout: .board,
      firstFields: [
        for (final field in ticketFields)
          changedField(field, several: field.id == 'state'),
      ],
    );
    await kit.workspace.apply(
      mutation(
        .changeValues,
        block: tickets,
        row: kit.id('t1'),
        field: kit.id('state'),
        cell: optionsValue([kit.id('done')]),
        from: emptyValue,
      ),
    );
    await tester.pumpAndSettle();
    final open = inside(column('Open'), card('Login fails'));
    final done = inside(column('Done'), card('Login fails'));
    expectOne(open);
    expectOne(done);
    await tester.timedDrag(
      done,
      tester.getCenter(inside(column('Open'), card('Refund'))) -
          tester.getCenter(done),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(held(tickets, 't1', kit.id('state'))?.options, [kit.id('open')]);
    expectOne(open);
    expectNone(done);
  });

  testWidgets('a card dragged out of a column leaves every value of its own '
      'Table the column stands for', (tester) async {
    await showBoth(
      tester,
      layout: .board,
      secondFields: [
        requestFields.first,
        changedField(
          field('progress', 'Status', .select, [
            ('todo', 'Open'),
            ('waiting', 'Waiting'),
            ('closed', 'Closed'),
          ]),
          several: true,
        ),
      ],
    );
    await kit.workspace.apply(
      mutation(
        .changeValues,
        block: requests,
        row: kit.id('q1'),
        field: kit.id('progress'),
        cell: optionsValue([kit.id('waiting')]),
        from: emptyValue,
      ),
    );
    await kit.workspace.apply(
      mutation(
        .joinValue,
        page: kit.page,
        view: view().id,
        block: requests,
        option: kit.id('waiting'),
        value: valueId('Status', 'Open'),
      ),
    );
    await tester.pumpAndSettle();
    final open = inside(column('Open'), card('Refund'));
    expectOne(open);
    await tester.timedDrag(
      open,
      tester.getCenter(column('Closed')) - tester.getCenter(open),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(held(requests, 'q1', kit.id('progress'))?.options, [
      kit.id('closed'),
    ]);
    expectNone(open);
  });

  testWidgets('a value moved under another joins their cards', (tester) async {
    await showBoth(tester, layout: .board);
    await openFields(tester);
    await tap(tester, find.byKey(Key('values ${columnId('Status')}')));
    expectOne(find.text('Not in Tickets.'));
    await tap(tester, find.byKey(Key('value $requests ${kit.id('waiting')}')));
    await tap(
      tester,
      inside(find.byKey(const Key('value menu')), find.text('Open')),
    );
    final placed = kit.applied(.joinValue).single;
    expect(
      (placed.option, placed.value),
      (kit.id('waiting'), valueId('Status', 'Open')),
    );
    await key(tester, .escape);
    expectNone(find.byKey(const Key('view fields')));
    expectNone(column('Waiting'));
    expectOne(inside(column('Open'), find.text('Dark mode')));
  });

  testWidgets('Fields and values takes a field out of a column and brings it '
      'back', (tester) async {
    await showBoth(tester);
    await openFields(tester);
    await tap(tester, find.byKey(Key('open field ${columnId('Status')}')));
    await tap(tester, find.byKey(Key('field of $requests')));
    await tap(tester, menuRow('Nothing'));
    expect(kit.applied(.joinField).single.column, isNull);
    await tap(tester, find.byKey(Key('field of $requests')));
    await tap(tester, menuRow('Status'));
    final back = kit.applied(.joinField).last;
    expect(
      (back.block, back.field, back.column),
      (requests, kit.id('progress'), columnId('Status')),
    );
    expectOne(find.byKey(Key('values ${columnId('Status')}')));
  });

  testWidgets('a field of the same name and another kind asks before the '
      'Table changes', (tester) async {
    await showBoth(tester);
    await openFields(tester);
    expectOne(find.text('Number in Tickets, text in Requests'));
    await tap(tester, find.byKey(Key('open field ${columnId('Size')}')));
    expectOne(
      find.textContaining(
        '1 of 2 values are numbers. “large” stays as text and is left out of '
        'sums.',
      ),
    );
    await tap(tester, find.text('Change to Number'));
    final changed = kit.applied(.setFieldKind).single;
    expect(
      (changed.block, changed.field, changed.fieldKind),
      (requests, kit.id('size'), BridgeFieldKind.number),
    );
    expectNone(find.text('Change to Number'));
  });

  testWidgets('a clash with a Phone makes the other field a Phone too', (
    tester,
  ) async {
    await showBoth(tester);
    kit
      ..change(
        mutation(
          .setFieldAddress,
          block: tickets,
          field: kit.id('points'),
          address: .phone,
        ),
      )
      ..change(
        mutation(
          .setFieldKind,
          block: requests,
          field: kit.id('size'),
          fieldKind: .number,
        ),
      );
    await tester.pumpAndSettle();
    await openFields(tester);
    expectOne(find.text('Phone in Tickets, number in Requests'));
    await tap(tester, find.byKey(Key('open field ${columnId('Size')}')));
    expectOne(find.text('Make “Size” a phone number in Requests?'));
    await tap(tester, find.text('Change to Phone'));
    final size = kit.core
        .database(requests)
        .fields
        .singleWhere((field) => field.id == kit.id('size'));
    expect(
      (size.kind, size.address),
      (BridgeFieldKind.text, BridgeAddressKind.phone),
    );
    expectNone(find.text('Change to Phone'));
  });

  testWidgets('a column takes a name of its own in the View and '
      'hides', (tester) async {
    await showBoth(tester);
    final owner = columnId('Owner');
    await openColumn(tester, 'Owner');
    await tester.enterText(
      inside(find.byKey(const Key('field menu')), find.byType(TextField)),
      'Assignee',
    );
    await key(tester, .enter);
    final named = kit.applied(.nameColumn).single;
    expect((named.column, named.text), (owner, 'Assignee'));
    expect(kit.core.database(tickets).fields[2].name, 'Owner');
    await openColumn(tester, 'Assignee');
    await tap(tester, find.text('Hide in this View'));
    expectNone(header('Assignee'));
    expect(kit.applied(.removeField), isEmpty);
  });

  testWidgets('the Table column hides like any other and returns from '
      'Fields', (tester) async {
    await showBoth(tester);
    await openColumn(tester, 'Table');
    await tap(tester, find.text('Hide in this View'));
    final hidden = kit.applied(.showColumn).single;
    expect((hidden.column, hidden.on_), (tableColumn, false));
    expectNone(header('Table'));
    change(.setTabLayout, layout: .board, tab: true);
    await tester.pumpAndSettle();
    expectNone(inside(card('Refund'), find.text('Requests')));
    await tap(tester, card('Refund'));
    expectOne(
      inside(find.byKey(const Key('row popover')), find.text('Requests')),
    );
    await key(tester, .escape);
    await openFields(tester);
    await tap(tester, find.bySemanticsLabel('Show Table'));
    await key(tester, .escape);
    expectOne(inside(card('Refund'), find.text('Requests')));
  });

  testWidgets('a Board without a select field gets one in every Table of the '
      'View and groups by it', (tester) async {
    await showBoth(
      tester,
      layout: .board,
      firstFields: [ticketFields.first],
      secondFields: [requestFields.first],
    );
    await tap(tester, find.text('Add a select field to all Tables'));
    expect(kit.applied(.addField), isEmpty);
    final added = kit.applied(.addColumn).single;
    expect(added.tables, [tickets, requests]);
    expect(kit.core.database(tickets).fields.last.options.length, 3);
    expect(kit.core.database(requests).fields.last.options.length, 3);
    expectOne(column('In progress'));
    await tester.timedDrag(
      card('Refund'),
      tester.getCenter(column('In progress')) -
          tester.getCenter(card('Refund')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expectOne(inside(column('In progress'), find.text('Refund')));
    final status = kit.core.database(requests).fields.last;
    expect(held(requests, 'q1', status.id)?.text, status.options[1].id);
  });

  testWidgets('a Calendar without a date field gets one in every Table of the '
      'View', (tester) async {
    await showBoth(tester, layout: .calendar);
    await tap(tester, find.text('Add a date field to all Tables'));
    final added = kit.applied(.addColumn).single;
    expect(added.tables, [tickets, requests]);
    expectOne(find.byKey(const Key('calendar span')));
    expectNone(find.text('Add a date field to all Tables'));
  });

  testWidgets('a title the first field of its Table does not take stays in '
      'the line and says so', (tester) async {
    await showBoth(
      tester,
      secondFields: [field('amount', 'Amount', .number), ...requestFields],
    );
    final typed = find.byKey(const Key('new row title'));
    String text() => tester.widget<TextField>(typed).controller!.text;
    const refusal = '“Amount” in Requests takes a number';
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(typed, 'Acme March');
    await key(tester, .enter);
    expect(kit.applied(.addViewRow), isEmpty);
    expect(text(), 'Acme March');
    expectOne(find.text(refusal));
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
    expect(text(), 'Acme March');
    await tester.enterText(typed, '12');
    await tester.pumpAndSettle();
    expectNone(find.text(refusal));
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect(added.cells.single.value.number, 12);
    await tester.enterText(typed, 'Acme March');
    await key(tester, .enter);
    await tap(tester, find.byKey(const Key('new row table')));
    await tap(tester, find.byKey(Key('new in $tickets')));
    expectNone(find.text(refusal));
    await key(tester, .enter);
    expect(kit.applied(.addViewRow).last.block, tickets);
  });

  testWidgets('titles whose rows could not be added all come back into the '
      'line', (tester) async {
    await showBoth(tester);
    final typed = find.byKey(const Key('new row title'));
    String text() => tester.widget<TextField>(typed).controller!.text;
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    final gate = Completer<void>();
    kit.core
      ..refuseKinds = {.addViewRow}
      ..gate = gate;
    await tester.enterText(typed, 'First');
    await key(tester, .enter);
    await tester.enterText(typed, 'Second');
    gate.complete();
    await tester.pumpAndSettle();
    expect(text(), 'Second');
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
    expectOne(typed);
    kit.core.refuseKinds = {};
    await key(tester, .enter);
    expect(text(), isNotEmpty);
    await key(tester, .enter);
    final added = kit.applied(.addViewRow);
    expect(
      {for (final row in added) row.cells.single.value.text},
      {'First', 'Second'},
    );
    expect(text(), isEmpty);
  });

  testWidgets('a title refused while another is typed waits for the line and '
      'comes back with its Table', (tester) async {
    await showBoth(tester);
    final line = NewLine(tester, kit);
    await line.open(requests);
    line.hold();
    await line.type('Refund');
    await line.enter();
    await line.choose(tickets);
    await line.type('Login');
    await line.answer(refused: true);
    expect((line.title, line.table), ('Login', 'Tickets'));
    await line.type('');
    await line.leave();
    expect((line.title, line.table), ('Refund', 'Requests'));
    await line.leave();
    expect((line.title, line.isOpen), ('', true));
    await line.answer(refused: false);
    expect(line.isOpen, isFalse);
    expect(line.added, [('Refund', requests)]);
  });

  testWidgets('a title entered after the line was left is not lost when it '
      'closes', (tester) async {
    await showBoth(tester);
    final line = NewLine(tester, kit);
    await line.open(requests);
    line.hold();
    await line.type('First');
    await line.leave();
    await line.type('Second');
    await line.enter();
    await line.answer(refused: false);
    await line.answer(refused: true);
    expect((line.title, line.table), ('Second', 'Requests'));
    await key(tester, .escape);
    expect(line.isOpen, isFalse);
    expect(line.added, [('First', requests)]);
  });

  for (var seed = 0; seed < 8; seed++) {
    testWidgets('no typed title is lost, doubled or added to another Table '
        '($seed)', (tester) async {
      await showBoth(tester);
      final random = Random(seed);
      final line = NewLine(tester, kit);
      final names = {tickets: 'Tickets', requests: 'Requests'};
      final wanted = <String, String>{};
      late String chosen;
      Future<void> open() async {
        await line.open(tickets);
        chosen = line.table == 'Tickets' ? tickets : requests;
      }

      await open();
      line.hold();
      for (var step = 0; step < 50; step++) {
        final shown = line.title;
        switch (random.nextInt(10)) {
          case 0 || 1 || 2 when shown.isEmpty:
            await line.type('Title $step');
            wanted['Title $step'] = chosen;
          case 3 || 4:
            await line.enter();
          case 5:
            final table = random.nextBool() ? tickets : requests;
            await line.choose(table);
            chosen = table;
            if (shown.isNotEmpty) wanted[shown] = table;
          case 6 when random.nextInt(3) == 0:
            await line.type('');
            wanted.remove(shown);
          case 7:
            await line.leave();
          default:
            await line.answer(refused: random.nextBool());
        }
        final added = line.added;
        final reason = 'step $step';
        expect({
          for (final (title, _) in added) title,
        }, hasLength(added.length));
        for (final (title, table) in added) {
          expect(names[table], names[wanted[title]], reason: '$reason $title');
        }
        if (!line.isOpen) {
          expect(added, hasLength(wanted.length), reason: reason);
          await open();
        } else if (line.title.isNotEmpty) {
          expect(line.table, names[wanted[line.title]], reason: reason);
        }
      }
      for (var left = 0; line.isOpen && left < 100; left++) {
        await line.leave();
        await line.answer(refused: false);
      }
      expect({for (final (title, table) in line.added) title: table}, wanted);
    });
  }

  testWidgets('a sum over several currencies says so in the footer and under '
      'a group', (tester) async {
    BridgeNumberFormat money(String code) => BridgeNumberFormat(
      style: .currency,
      currency: code,
      decimals: 2,
      thousands: true,
    );
    await showBoth(tester);
    kit.change(
      mutation(
        .setFieldKind,
        block: requests,
        field: kit.id('size'),
        fieldKind: .number,
      ),
    );
    for (final (table, field, code) in [
      (tickets, 'points', 'EUR'),
      (requests, 'size', 'USD'),
    ]) {
      kit.change(
        mutation(
          .setFieldFormat,
          block: table,
          field: kit.id(field),
          format: money(code),
        ),
      );
    }
    kit.change(
      mutation(
        .setTabTotal,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: columnId('Size'),
        total: .sum,
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Several currencies', findRichText: true));
    change(.setTabGroup, field: columnId('Status'), tab: true);
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Several currencies', findRichText: true),
      findsAtLeastNWidgets(2),
    );
  });

  testWidgets('a View that names a deleted Table takes other Tables '
      'again', (tester) async {
    await showBoth(tester);
    final gone = kit
        .change(
          mutation(.createTable, area: kit.core.areas.first.id, text: 'Old'),
        )
        .block!;
    final shown = change(
      .setViewTables,
      tables: [tickets, requests, gone],
    ).action;
    kit
      ..change(mutation(.removeView, page: kit.page, view: view().id))
      ..change(mutation(.deleteTable, block: gone));
    kit.core.now((bridge) => bridge.restore(page: kit.page, to: shown));
    await tester.pumpAndSettle();
    expect(view().tables, [tickets, requests, gone]);
    kit.core.applied.clear();
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.text('Show 4 rows'));
    final set = kit.applied(.setViewTables).single;
    expect(set.tables, [tickets, requests]);
  });

  testWidgets('a day of the Calendar offers only the Tables with that '
      'date', (tester) async {
    await showBoth(tester);
    final now = DateTime.now();
    final day = DateFormat('yyyy-MM-dd')
        .format(DateTime(now.year, now.month, 7));
    kit.change(
      mutation(
        .addColumn,
        page: kit.page,
        view: view().id,
        tables: [requests],
        text: 'Due',
        fieldKind: .date,
      ),
    );
    final due = kit.core.database(requests).fields.last.id;
    change(.setTabDate, field: columnId('Due'), tab: true);
    change(.setTabLayout, layout: .calendar, tab: true);
    await tester.pumpAndSettle();
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(Key('day $day'))),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('add on $day')));
    await tester.enterText(find.byKey(const Key('new row title')), 'Export');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect(added.block, requests);
    expect(
      {for (final cell in added.cells) cell.field: cell.value.text},
      {due: day, kit.id('title'): 'Export'},
    );
    await key(tester, .escape);
    expectOne(
      inside(find.byKey(Key('day $day')), find.text('Export · Requests')),
    );
  });

  testWidgets('a Table not open to the person is named by no one and its rows '
      'are left out', (tester) async {
    await showBoth(tester);
    final third = kit
        .change(
          mutation(.createTable, area: kit.core.areas.first.id, text: 'Third'),
        )
        .block!;
    change(.setViewTables, tables: [tickets, requests, third]);
    kit.core.closedTables = true;
    kit.change(mutation(.deleteTable, block: requests));
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Some Tables of this View are not open'));
    expectOne(find.text('Login fails'));
    expectNone(find.text('Refund'));
    expectNone(kit.inTable(find.textContaining('Requests')));
  });

  testWidgets('deleting a row removes it from its own Table', (tester) async {
    await showBoth(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(tester.getCenter(find.text('Refund')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('row menu button')));
    await tap(tester, find.text('Delete row'));
    final removed = kit.applied(.removeRow).single;
    expect((removed.block, removed.row), (requests, kit.id('q1')));
    expectNone(find.text('Refund'));
  });

  testWidgets('back to one Table keeps the View and its fields', (
    tester,
  ) async {
    await showBoth(tester);
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.byKey(Key('choose $tickets')));
    await tap(tester, find.text('Show 2 rows'));
    expect(view().tables, isEmpty);
    expectOne(find.text('Refund'));
    expectNone(find.text('Login fails'));
    expectOne(header('Size'));
  });
}
