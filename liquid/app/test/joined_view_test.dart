import 'dart:async';
import 'dart:math' hide Rectangle;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/joined.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/cell_values.dart';

import 'package:liquid/src/workspace/lookup.dart';
import 'package:liquid/src/workspace/print_html.dart' show PrintSettings;
import 'package:liquid/src/workspace/print_page.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart';

BridgeField field(
  String id,
  String name,
  FieldKind kind, [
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
      .widget<Text>(inside(keyed('new row table'), find.byType(Text)))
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
    await letArrive(tester, asked);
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
  }) => kit.change(
    mutation(kind, page: kit.page, view: view().id, tables: tables),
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
          rowWith(id, {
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
      kit.retab((tab) => copiedTab(tab, layout: layout));
    }
    await tester.pumpAndSettle();
  }

  testWidgets('a joined View rereads its native NOW formula', (tester) async {
    await showBoth(
      tester,
      secondFields: [
        ...requestFields,
        const BridgeField(
          id: 'clock',
          name: 'Clock',
          kind: .formula,
          options: [],
          formula: 'NOW()',
        ),
      ],
    );
    kit.core.asked.clear();
    kit.core.pass(const Duration(minutes: 1));
    final left = 60000 - DateTime.now().millisecondsSinceEpoch % 60000;
    await tester.pump(Duration(milliseconds: left + 100));
    await tester.pumpAndSettle();
    expect(
      kit.core.asked.where((q) => q.kind == .rows && q.view == view().id),
      hasLength(1),
    );
  });

  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );

  Finder card(String name) => around(find.text(name), keyed('board card'));

  Finder cellOf(String table, String row, String field) =>
      find.byKey(ValueKey('cell $table/${kit.id(row)} ${columnId(field)}'));

  Finder header(String name) => inside(keyed('table columns'), find.text(name));

  Future<void> openColumn(WidgetTester tester, String name) => tap(
    tester,
    inside(
      find.ancestor(of: header(name), matching: find.byType(Row)).first,
      find.byKey(const Key('column menu')),
    ),
  );

  Future<void> openFields(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('table fields')));
    final fields = find.text('Fields of the Tables…');
    if (fields.evaluate().isNotEmpty) await tap(tester, fields);
  }

  testWidgets('Tables… joins a second Table: rows of both, a Table column and '
      'the fields of the first', (tester) async {
    await showBoth(tester, both: false);
    await kit.workspace.moveEntry(requests, table: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    double right(String table) => tester
        .getTopRight(inside(keyed('choose $table'), find.text('2 rows')))
        .dx;
    expect(right(tickets), right(requests));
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

  testWidgets('probe interrupted Requests edit is never shown under Tickets', (
    tester,
  ) async {
    await showBoth(tester);
    kit.change(
      mutation(
        .setFieldKind,
        block: requests,
        field: kit.id('size'),
        fieldKind: .number,
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, cellOf(requests, 'q1', 'Size'));
    await key(tester, .enter);
    await tester.enterText(
      inside(find.byKey(const Key('table rows')), find.byType(EditableText)),
      '987x',
    );
    kit.change(mutation(.removeView, page: kit.page, view: view().id));
    await tester.pumpAndSettle();
    expect(kit.workspace.pendingValues.drafts.single.text, '987x');
    kit.workspace.openTable(tickets);
    await tester.pumpAndSettle();
    expectOne(find.text('Login fails'));
    expect(kit.applied(.setCell), isEmpty);
    expectNone(kit.inTable(find.text('987x')));
    kit.workspace.openTable(requests);
    await tester.pumpAndSettle();
    expectOne(kit.inTable(find.text('987x')));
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

  testWidgets('New requires the link used by this row', (tester) async {
    await showBoth(
      tester,
      secondFields: [...requestFields, field('parent', 'Parent', .link)],
    );
    kit.change(
      mutation(
        .setFieldLink,
        block: requests,
        field: kit.id('parent'),
        link: tickets,
      ),
    );
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [BridgeFilter(field: columnId('Parent'), matches: .thisRow)],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('New in Requests'));
  });

  testWidgets('a filter by ID keeps New for every Table and gives the new row '
      'no ID', (tester) async {
    await showBoth(tester, numbered: true);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: columnId('ID'),
            matches: .contains,
            value: text('REQ'),
          ),
        ],
      ),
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

  testWidgets('List adds to the chosen Table and opens its row', (
    tester,
  ) async {
    await showBoth(tester, layout: .list);
    await tap(tester, keyed('list new'));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(keyed('new row title'), 'Export');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect((added.block, added.cells.single.value.text), (requests, 'Export'));
    await key(tester, .escape);
    await tap(tester, find.text('Export'));
    expectOne(keyed('row page table'));
  });

  testWidgets('quit submits a new row with a chosen Table', (tester) async {
    await showBoth(tester);
    await tap(tester, find.text('New'));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(keyed('new row title'), 'Export');
    await kit.workspace.drain();
    final added = kit.applied(.addViewRow).single;
    expect((added.block, added.cells.single.value.text), (requests, 'Export'));
  });

  testWidgets('New asks for the Table once, adds there and keeps the line '
      'open', (tester) async {
    await showBoth(tester);
    await tap(tester, find.text('New'));
    expectOne(find.byKey(const Key('new row tables')));
    await tap(tester, find.byKey(Key('new in $requests')));
    await tester.enterText(keyed('new row title'), 'Export to PDF');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect((added.block, added.last), (requests, true));
    expect(added.cells.single.value.text, 'Export to PDF');
    expectOne(find.text('Export to PDF'));
    expectOne(find.byKey(const Key('new row')));
    await key(tester, .escape);
    await tap(tester, find.text('New'));
    expectNone(find.byKey(const Key('new row tables')));
    expectOne(inside(keyed('new row table'), find.text('Requests')));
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
    await tap(tester, inside(keyed('value menu'), find.text('Open')));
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

  testWidgets('a field of the same name and another kind asks before the '
      'Table changes', (tester) async {
    await showBoth(tester);
    await openFields(tester);
    expectOne(find.text('Number in Tickets, text in Requests'));
    await tap(tester, find.byKey(Key('open field ${columnId('Size')}')));
    expectTextWith(
      '1 of 2 values are numbers. “large” stays as text and is left out of '
      'sums.',
    );
    await tap(tester, find.text('Change to Number'));
    final fields = kit.core.database(requests).fields;
    expect(fields.byId(kit.id('size'))?.kind, FieldKind.number);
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
    expect((size.kind, size.address), (FieldKind.text, AddressKind.phone));
    expectNone(find.text('Change to Phone'));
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
    await letArrive(tester, gate);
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
    kit.retab(
      (tab) => copiedTab(
        tab,
        totals: [BridgeFieldTotal(field: columnId('Size'), total: .sum)],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Several currencies', findRichText: true));
    final printed = await tester.runAsync(
      () => PrintPage(
        kit.workspace,
        NumberFormat.decimalPattern('en_US'),
        'en_US',
      ).render(kit.page, const PrintSettings(), subpages: false),
    );
    expect(printed!.split('<body>').last, contains('Several currencies'));
    kit.retab((tab) => copiedTab(tab, group: (columnId('Status'),)));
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
    BridgeRestored restore([String? told]) => kit.core.now(
      (bridge) =>
          bridge.restore(page: kit.page, to: shown, fields: false, told: told),
    );
    restore(restore().asks!.mark);
    await tester.pumpAndSettle();
    expect(view().tables, [tickets, requests, gone]);
    kit.core.applied.clear();
    await tap(tester, find.byKey(const Key('view actions')));
    await tapTexts(tester, ['Tables…', 'Show 4 rows']);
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
    kit.retab((tab) => copiedTab(tab, date: (columnId('Due'),)));
    kit.retab((tab) => copiedTab(tab, layout: .calendar));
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
    expectTexts(['Login fails'], none: ['Refund']);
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
    expect(kit.core.rowsOf(requests).single.id, kit.id('q2'));
    expectOne(find.text('Login fails'));
    expectNone(find.text('Refund'));
  });

  testWidgets('a row is opened from its own Table', (tester) async {
    await showBoth(tester, numbered: true);
    await tap(tester, cellOf(requests, 'q1', 'ID'));
    await key(tester, .space);
    final title = find.byKey(const Key('page-title'));
    expect(tester.widget<TextField>(title).controller!.text, 'Refund');
  });

  testWidgets('a new row takes the value its Table is filtered to', (
    tester,
  ) async {
    await showBoth(tester);
    final waiting = BridgeFilter(
      field: columnId('Status'),
      matches: .is_,
      value: pick(valueId('Status', 'Waiting')),
    );
    kit.retab((tab) => copiedTab(tab, filters: [waiting]));
    await tester.pumpAndSettle();
    await tap(tester, find.text('New in Requests'));
    await tester.enterText(find.byKey(const Key('new row title')), 'Export');
    await key(tester, .enter);
    final added = kit.applied(.addViewRow).single;
    expect({
      for (final cell in added.cells) cell.field: cell.value.text,
    }, containsPair(kit.id('progress'), kit.id('waiting')));
  });

  testWidgets('a joined column is renamed in the View only', (tester) async {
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
  });

  testWidgets('a Calendar adds its date field to every Table', (tester) async {
    await showBoth(tester, layout: .calendar);
    await tap(tester, find.text('Add a date field to all Tables'));
    expect(kit.applied(.addColumn).single.tables, [tickets, requests]);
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
    expectTexts(['Refund'], none: ['Login fails']);
    expectOne(header('Size'));
  });

  testWidgets('a row button presses in the Table of its row', (tester) async {
    await showBoth(
      tester,
      firstFields: assigningFields,
      secondFields: assigningFields,
    );
    AssigningTable(kit.core, requests).automate(assignOf());
    await tester.pumpAndSettle();
    await tap(tester, find.byType(CellButton).last);
    final pressed = kit.core.called('press').single;
    expect((pressed['table'], pressed['row']), (requests, kit.id('q2')));
  });
}
