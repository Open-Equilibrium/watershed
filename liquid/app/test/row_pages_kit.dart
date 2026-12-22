import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_kit.dart';

const _open = BridgeOption(id: 'open', name: 'Open', color: 0);
const _done = BridgeOption(id: 'done', name: 'Done', color: 5);

BridgeField _field(
  String id,
  String name,
  BridgeFieldKind kind, {
  List<BridgeOption> options = const [],
  String? link,
  String prefix = '',
}) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: options,
  formula: '',
  link: link,
  prefix: prefix,
);

BridgeRow _row(
  String id,
  String title, {
  String? epic,
  String? due,
  BridgeCell? number,
}) => BridgeRow(
  id: id,
  cells: [
    if (number != null) BridgeFieldCell(field: 'id', value: number),
    BridgeFieldCell(
      field: 'title',
      value: cell(BridgeCellKind.text, text: title),
    ),
    BridgeFieldCell(
      field: 'status',
      value: cell(BridgeCellKind.select, text: 'open'),
    ),
    if (due != null)
      BridgeFieldCell(
        field: 'due',
        value: cell(BridgeCellKind.date, text: due),
      ),
    if (epic != null)
      BridgeFieldCell(
        field: 'epic',
        value: BridgeCell(
          kind: BridgeCellKind.links,
          number: 0,
          checked: false,
          files: const [],
          links: [BridgeLinkedRow(id: epic, name: 'Reliable exports')],
        ),
      ),
  ],
  computed: const [],
);

class TicketKit extends PageKit {
  TicketKit() : super(statusBar: true);

  late String tickets;
  late String epics;

  String pageOf(String row) => fake.rowPageOf(row);

  Future<void> showTickets(
    WidgetTester tester, {
    BridgeLayout layout = BridgeLayout.table,
    Map<String, String> written = const {},
    List<BridgeCell>? ids,
  }) async {
    final due = DateTime.now().toIso8601String().substring(0, 10);
    await show(tester, [
      TablePart([
        _row(
          't1',
          'CSV export breaks',
          epic: 'e1',
          due: due,
          number: ids?.first,
        ),
        _row('t2', 'Quotes are lost', due: due, number: ids?.last),
      ]),
      TablePart([_row('e1', 'Reliable exports')]),
    ]);
    tickets = blockAt(0);
    epics = blockAt(1);
    _name(tickets, 'Tickets', [
      if (ids != null) _field('id', 'ID', BridgeFieldKind.id, prefix: 'APP'),
      _field('title', 'Title', BridgeFieldKind.text),
      _field(
        'status',
        'Status',
        BridgeFieldKind.select,
        options: const [_open, _done],
      ),
      _field('due', 'Due', BridgeFieldKind.date),
      _field('epic', 'Epic', BridgeFieldKind.link, link: epics),
    ]);
    _name(epics, 'Epics', [
      _field('title', 'Title', BridgeFieldKind.text),
      _field(
        'status',
        'Status',
        BridgeFieldKind.select,
        options: const [_open, _done],
      ),
    ]);
    for (final MapEntry(key: row, value: text) in written.entries) {
      fake.addSection(pageOf(row), text);
    }
    fake
      ..announce(BridgeResource(kind: BridgeResourceKind.table, block: tickets))
      ..announce(BridgeResource(kind: BridgeResourceKind.table, block: epics))
      ..announce(const BridgeResource(kind: BridgeResourceKind.tables));
    if (layout != BridgeLayout.table) {
      final view = fake.views[page]!.first;
      await workspace.apply(
        mutation(
          BridgeMutationKind.setTabLayout,
          page: page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: layout,
        ),
      );
    }
    await tester.pumpAndSettle();
  }

  void _name(String table, String name, List<BridgeField> fields) {
    fake.databases[table] = BridgeDatabase(name: name, fields: fields);
    final at = fake.tables.indexWhere((known) => known.id == table);
    fake.tables[at] = BridgeTable(
      id: table,
      area: fake.tables[at].area,
      name: name,
      icon: '',
      protected: false,
    );
  }

  Future<void> openRow(WidgetTester tester, String table, String row) async {
    await workspace.openRow(table, row);
    await tester.pumpAndSettle();
  }

  String titleShown(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('page-title')))
      .controller!
      .text;

  Finder gridCell(String row, String field) =>
      find.byKey(ValueKey('cell $row $field'));
}

final rowPageMark = find.byTooltip('Has a Page');
