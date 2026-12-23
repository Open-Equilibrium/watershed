import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/joined_data.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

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

BridgeCell text(String text) => cell(BridgeCellKind.text, text: text);
BridgeCell pick(String option) => cell(BridgeCellKind.select, text: option);

final ticketFields = [
  field('subject', 'Subject', BridgeFieldKind.text),
  field('state', 'Status', BridgeFieldKind.select, [
    ('open', 'Open'),
    ('done', 'Done'),
  ]),
  field('owner', 'Owner', BridgeFieldKind.text),
  field('points', 'Size', BridgeFieldKind.number),
];

final requestFields = [
  field('title', 'Title', BridgeFieldKind.text),
  field('progress', 'Status', BridgeFieldKind.select, [
    ('todo', 'Open'),
    ('waiting', 'Waiting'),
  ]),
  field('size', 'Size', BridgeFieldKind.text),
];

void main() {
  final kit = PageKit();
  late String tickets;
  late String requests;

  BridgeView view() => kit.fake.views[kit.page]!.first;

  BridgeRow kept(String table, String id) =>
      kit.fake.rows[table]!.firstWhere((row) => row.id == id);

  BridgeCell? held(String table, String id, String field) => kept(
    table,
    id,
  ).cells.where((cell) => cell.field == field).firstOrNull?.value;

  Future<BridgeApplied> change(
    BridgeMutationKind kind, {
    List<String> tables = const [],
    String? column,
    BridgeLayout layout = BridgeLayout.table,
    String? field,
    List<BridgeFilter> filters = const [],
    bool on = false,
    bool tab = false,
  }) => kit.workspace.apply(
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
    BridgeLayout layout = BridgeLayout.table,
    bool joined = true,
    List<BridgeField>? firstFields,
    List<BridgeField>? secondFields,
  }) async {
    await kit.show(tester, [
      TablePart([
        row('t1', {
          'subject': text('Login fails'),
          'state': pick('open'),
          'points': cell(BridgeCellKind.number, number: 5),
        }),
        row('t2', {
          'subject': text('Slow start'),
          'state': pick('done'),
          'owner': text('Ada'),
        }),
      ], fields: firstFields ?? ticketFields),
      TablePart([
        row('q1', {
          'title': text('Refund'),
          'progress': pick('todo'),
          'size': text('3'),
        }),
        row('q2', {
          'title': text('Dark mode'),
          'progress': pick('waiting'),
          'size': text('large'),
        }),
      ], fields: secondFields ?? requestFields),
    ]);
    [tickets, requests] = [
      for (final view in kit.fake.views[kit.page]!) view.block,
    ];
    for (final (table, name) in [
      (tickets, 'Tickets'),
      (requests, 'Requests'),
    ]) {
      await kit.workspace.apply(
        mutation(BridgeMutationKind.renameDatabase, block: table, text: name),
      );
    }
    final second = kit.fake.views[kit.page]![1];
    await kit.workspace.apply(
      mutation(BridgeMutationKind.removeView, page: kit.page, view: second.id),
    );
    if (joined) {
      await change(
        BridgeMutationKind.setViewTables,
        tables: [tickets, requests],
      );
    }
    if (layout != BridgeLayout.table) {
      await change(BridgeMutationKind.setTabLayout, layout: layout, tab: true);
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
      find.byKey(ValueKey('cell $table/$row $field'));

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
    await showBoth(tester, joined: false);
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.byKey(Key('choose $requests')));
    expectOne(find.textContaining('2 fields joined.'));
    await tap(tester, find.text('Show 4 rows'));
    final set = kit.applied(BridgeMutationKind.setViewTables).single;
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
    await tester.tap(cellOf(requests, 'q1', 'subject'));
    await tester.pump();
    await tester.tap(cellOf(requests, 'q1', 'subject'));
    await tester.pumpAndSettle();
    await tester.enterText(
      inside(find.byKey(const Key('table rows')), find.byType(EditableText)),
      'Refund now',
    );
    await key(tester, LogicalKeyboardKey.enter);
    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect((set.block, set.row, set.field), (requests, 'q1', 'title'));
    expectOne(find.text('Refund now'));
  });

  testWidgets('a cell whose Table lacks the field says so and adds the field '
      'there', (tester) async {
    await showBoth(tester);
    await tap(tester, cellOf(requests, 'q1', 'owner'));
    expect(kit.applied(BridgeMutationKind.setCell), isEmpty);
    expectOne(find.text('Requests has no field “Owner”.'));
    await tap(tester, find.text('Add “Owner” to Requests'));
    final added = kit.applied(BridgeMutationKind.addColumn).single;
    expect(added.tables, [requests]);
    expect((added.text, added.column), ('Owner', 'owner'));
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
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addViewRow).single;
    expect((added.block, added.last), (requests, true));
    expect(added.cells.single.value.text, 'Export to PDF');
    expectOne(find.text('Export to PDF'));
    expectOne(find.byKey(const Key('new row')));
    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, find.text('New'));
    expectNone(find.byKey(const Key('new row tables')));
    expectOne(
      inside(find.byKey(const Key('new row table')), find.text('Requests')),
    );
  });

  testWidgets('a filter only one Table can meet names that Table at New and '
      'fills its value', (tester) async {
    await showBoth(tester);
    await change(
      BridgeMutationKind.setTabFilter,
      tab: true,
      filters: [
        BridgeFilter(
          field: 'state',
          matches: BridgeMatch.is_,
          value: pick('$requests/waiting'),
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
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addViewRow).single;
    expect(
      {for (final cell in added.cells) cell.field: cell.value.text},
      {'progress': 'waiting', 'title': 'Export to PDF'},
    );
  });

  testWidgets('a card dropped on a value takes the option of its own '
      'Table', (tester) async {
    await showBoth(tester, layout: BridgeLayout.board);
    expectOne(inside(card('Refund'), find.text('Requests')));
    await tester.timedDrag(
      card('Dark mode'),
      tester.getCenter(column('Open')) - tester.getCenter(card('Dark mode')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expect(held(requests, 'q2', 'progress')?.text, 'todo');
    expectOne(inside(column('Open'), find.text('Dark mode')));
  });

  testWidgets('a card over a value its Table lacks says why and stays where '
      'it was', (tester) async {
    await showBoth(tester, layout: BridgeLayout.board);
    final drag = await tester.startGesture(tester.getCenter(card('Refund')));
    await drag.moveBy(const Offset(12, 0));
    await drag.moveTo(tester.getCenter(column('Done')));
    await tester.pump();
    await drag.moveBy(const Offset(4, 4));
    await tester.pump();
    expectOne(find.text('Requests has no “Done”'));
    await drag.up();
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.setCell), isEmpty);
    expect(kit.applied(BridgeMutationKind.moveViewRow), isEmpty);
    expectOne(inside(column('Open'), find.text('Refund')));
  });

  testWidgets('a Table of several values joins one of one value: a card stands '
      'in each column and a drag changes the value it came from', (
    tester,
  ) async {
    await showBoth(
      tester,
      layout: BridgeLayout.board,
      firstFields: [
        for (final field in ticketFields)
          changedField(field, several: field.id == 'state'),
      ],
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.changeValues,
        block: tickets,
        row: 't1',
        field: 'state',
        cell: optionsValue(['done']),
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
    expect(held(tickets, 't1', 'state')?.options, ['open']);
    expectOne(open);
    expectNone(done);
  });

  testWidgets('a value moved under another joins their cards', (tester) async {
    await showBoth(tester, layout: BridgeLayout.board);
    await openFields(tester);
    await tap(tester, find.byKey(const Key('values state')));
    expectOne(find.text('Not in Tickets.'));
    await tap(tester, find.byKey(Key('value $requests waiting')));
    await tap(
      tester,
      inside(find.byKey(const Key('value menu')), find.text('Open')),
    );
    final joined = kit.applied(BridgeMutationKind.joinValue).single;
    expect((joined.option, joined.value), ('waiting', 'open'));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.byKey(const Key('view fields')));
    expectNone(column('Waiting'));
    expectOne(inside(column('Open'), find.text('Dark mode')));
  });

  testWidgets('Fields and values takes a field out of a column and brings it '
      'back', (tester) async {
    await showBoth(tester);
    await openFields(tester);
    await tap(tester, find.byKey(const Key('open field state')));
    await tap(tester, find.byKey(Key('field of $requests')));
    await tap(tester, menuRow('Nothing'));
    expect(kit.applied(BridgeMutationKind.joinField).single.column, isNull);
    await tap(tester, find.byKey(Key('field of $requests')));
    await tap(tester, menuRow('Status'));
    final back = kit.applied(BridgeMutationKind.joinField).last;
    expect(
      (back.block, back.field, back.column),
      (requests, 'progress', 'state'),
    );
    expectOne(find.byKey(const Key('values state')));
  });

  testWidgets('a field of the same name and another kind asks before the '
      'Table changes', (tester) async {
    await showBoth(tester);
    await openFields(tester);
    expectOne(find.text('Number in Tickets, text in Requests'));
    await tap(tester, find.byKey(const Key('open field points')));
    expectOne(
      find.textContaining(
        '1 of 2 values are numbers. “large” stays as text and is left out of '
        'sums.',
      ),
    );
    await tap(tester, find.text('Change to Number'));
    final changed = kit.applied(BridgeMutationKind.setFieldKind).single;
    expect(
      (changed.block, changed.field, changed.fieldKind),
      (requests, 'size', BridgeFieldKind.number),
    );
    expectNone(find.text('Change to Number'));
  });

  testWidgets('a column takes a name of its own in the View and '
      'hides', (tester) async {
    await showBoth(tester);
    await openColumn(tester, 'Owner');
    await tester.enterText(
      inside(find.byKey(const Key('field menu')), find.byType(TextField)),
      'Assignee',
    );
    await key(tester, LogicalKeyboardKey.enter);
    final named = kit.applied(BridgeMutationKind.nameColumn).single;
    expect((named.column, named.text), ('owner', 'Assignee'));
    expect(kit.fake.databases[tickets]!.fields[2].name, 'Owner');
    await openColumn(tester, 'Assignee');
    await tap(tester, find.text('Hide in this View'));
    expectNone(header('Assignee'));
    expect(kit.applied(BridgeMutationKind.removeField), isEmpty);
  });

  testWidgets('the Table column hides like any other and returns from '
      'Fields', (tester) async {
    await showBoth(tester);
    await openColumn(tester, 'Table');
    await tap(tester, find.text('Hide in this View'));
    final hidden = kit.applied(BridgeMutationKind.showColumn).single;
    expect((hidden.column, hidden.on_), (tableColumn, false));
    expectNone(header('Table'));
    await change(
      BridgeMutationKind.setTabLayout,
      layout: BridgeLayout.board,
      tab: true,
    );
    await tester.pumpAndSettle();
    expectNone(inside(card('Refund'), find.text('Requests')));
    await tap(tester, card('Refund'));
    expectOne(
      inside(find.byKey(const Key('row popover')), find.text('Requests')),
    );
    await key(tester, LogicalKeyboardKey.escape);
    await openFields(tester);
    await tap(tester, find.bySemanticsLabel('Show Table'));
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(inside(card('Refund'), find.text('Requests')));
  });

  testWidgets('a Board without a select field gets one in every Table of the '
      'View and groups by it', (tester) async {
    await showBoth(
      tester,
      layout: BridgeLayout.board,
      firstFields: [ticketFields.first],
      secondFields: [requestFields.first],
    );
    await tap(tester, find.text('Add a select field to all Tables'));
    expect(kit.applied(BridgeMutationKind.addField), isEmpty);
    final added = kit.applied(BridgeMutationKind.addColumn).single;
    expect(added.tables, [tickets, requests]);
    expect(kit.fake.databases[tickets]!.fields.last.options.length, 3);
    expect(kit.fake.databases[requests]!.fields.last.options.length, 3);
    expectOne(column('In progress'));
    await tester.timedDrag(
      card('Refund'),
      tester.getCenter(column('In progress')) -
          tester.getCenter(card('Refund')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    expectOne(inside(column('In progress'), find.text('Refund')));
    final status = kit.fake.databases[requests]!.fields.last;
    expect(held(requests, 'q1', status.id)?.text, status.options[1].id);
  });

  testWidgets('a Calendar without a date field gets one in every Table of the '
      'View', (tester) async {
    await showBoth(tester, layout: BridgeLayout.calendar);
    await tap(tester, find.text('Add a date field to all Tables'));
    final added = kit.applied(BridgeMutationKind.addColumn).single;
    expect(added.tables, [tickets, requests]);
    expectOne(find.byKey(const Key('calendar span')));
    expectNone(find.text('Add a date field to all Tables'));
  });

  testWidgets('a title the first field of its Table does not take stays in '
      'the line and says so', (tester) async {
    await showBoth(
      tester,
      secondFields: [
        field('amount', 'Amount', BridgeFieldKind.number),
        ...requestFields,
      ],
    );
    final typed = find.byKey(const Key('new row title'));
    String text() => tester.widget<TextField>(typed).controller!.text;
    const refusal = '“Amount” in Requests takes a number';
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(typed, 'Acme March');
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.applied(BridgeMutationKind.addViewRow), isEmpty);
    expect(text(), 'Acme March');
    expectOne(find.text(refusal));
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
    expect(text(), 'Acme March');
    await tester.enterText(typed, '12');
    await tester.pumpAndSettle();
    expectNone(find.text(refusal));
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addViewRow).single;
    expect(added.cells.single.value.number, 12);
    await tester.enterText(typed, 'Acme March');
    await key(tester, LogicalKeyboardKey.enter);
    await tap(tester, find.byKey(const Key('new row table')));
    await tap(tester, find.byKey(Key('new in $tickets')));
    expectNone(find.text(refusal));
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.applied(BridgeMutationKind.addViewRow).last.block, tickets);
  });

  testWidgets('titles whose rows could not be added all come back into the '
      'line', (tester) async {
    await showBoth(tester);
    final typed = find.byKey(const Key('new row title'));
    String text() => tester.widget<TextField>(typed).controller!.text;
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    final gate = Completer<void>();
    kit.fake
      ..refuseKinds = {BridgeMutationKind.addViewRow}
      ..gate = gate;
    await tester.enterText(typed, 'First');
    await key(tester, LogicalKeyboardKey.enter);
    await tester.enterText(typed, 'Second');
    gate.complete();
    await tester.pumpAndSettle();
    expect(text(), 'Second');
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
    expectOne(typed);
    kit.fake.refuseKinds = {};
    await key(tester, LogicalKeyboardKey.enter);
    expect(text(), isNotEmpty);
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addViewRow);
    expect(
      {for (final row in added) row.cells.single.value.text},
      {'First', 'Second'},
    );
    expect(text(), isEmpty);
  });

  testWidgets('a sum over several currencies says so in the footer and under '
      'a group', (tester) async {
    BridgeNumberFormat money(String code) => BridgeNumberFormat(
      style: BridgeNumberStyle.currency,
      currency: code,
      decimals: 2,
      thousands: true,
    );
    await showBoth(tester);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setFieldKind,
        block: requests,
        field: 'size',
        fieldKind: BridgeFieldKind.number,
      ),
    );
    for (final (table, field, code) in [
      (tickets, 'points', 'EUR'),
      (requests, 'size', 'USD'),
    ]) {
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.setFieldFormat,
          block: table,
          field: field,
          format: money(code),
        ),
      );
    }
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabTotal,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: 'points',
        total: BridgeTotal.sum,
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Several currencies', findRichText: true));
    await change(BridgeMutationKind.setTabGroup, field: 'state', tab: true);
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Several currencies', findRichText: true),
      findsAtLeastNWidgets(2),
    );
  });

  testWidgets('a View that names a deleted Table takes other Tables '
      'again', (tester) async {
    await showBoth(tester);
    kit.fake.nameDeletedTable(kit.page, 'gone');
    await tester.pumpAndSettle();
    expect(view().tables, [tickets, requests, 'gone']);
    kit.fake.applied.clear();
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.text('Show 4 rows'));
    final set = kit.applied(BridgeMutationKind.setViewTables).single;
    expect(set.tables, [tickets, requests]);
  });

  testWidgets('a day of the Calendar offers only the Tables with that '
      'date', (tester) async {
    await showBoth(tester);
    final now = DateTime.now();
    final day = DateFormat('yyyy-MM-dd')
        .format(DateTime(now.year, now.month, 7));
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addColumn,
        page: kit.page,
        view: view().id,
        tables: [requests],
        text: 'Due',
        fieldKind: BridgeFieldKind.date,
      ),
    );
    final due = kit.fake.databases[requests]!.fields.last.id;
    await change(
      BridgeMutationKind.setTabDate,
      field: '$requests/$due',
      tab: true,
    );
    await change(
      BridgeMutationKind.setTabLayout,
      layout: BridgeLayout.calendar,
      tab: true,
    );
    await tester.pumpAndSettle();
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(Key('day $day'))),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('add on $day')));
    await tester.enterText(find.byKey(const Key('new row title')), 'Export');
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addViewRow).single;
    expect(added.block, requests);
    expect(
      {for (final cell in added.cells) cell.field: cell.value.text},
      {due: day, 'title': 'Export'},
    );
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(
      inside(find.byKey(Key('day $day')), find.text('Export · Requests')),
    );
  });

  testWidgets('a Table not open to the person is named by no one and its rows '
      'are left out', (tester) async {
    await showBoth(tester);
    kit.fake.closed.add(requests);
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.table, block: tickets),
    );
    kit.fake.announce(
      BridgeResource(kind: BridgeResourceKind.views, page: kit.page),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Some Tables of this View are not open'));
    expectOne(find.text('Login fails'));
    expectNone(find.text('Refund'));
    expectNone(kit.inTable(find.textContaining('Requests')));
  });

  testWidgets('deleting a row removes it from its own Table', (tester) async {
    await showBoth(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text('Refund')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('row menu button')));
    await tap(tester, find.text('Delete row'));
    final removed = kit.applied(BridgeMutationKind.removeRow).single;
    expect((removed.block, removed.row), (requests, 'q1'));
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
