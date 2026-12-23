import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';

const _open = BridgeOption(id: 'open', name: 'Open', color: 0);
const _done = BridgeOption(id: 'done', name: 'Done', color: 5);

BridgeField _field(
  String id,
  String name,
  BridgeFieldKind kind, {
  List<BridgeOption> options = const [],
  String prefix = '',
}) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: options,
  formula: '',
  prefix: prefix,
  several: kind == .link,
);

BridgeRow _row(String id, String title, {String? due}) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(
      field: 'title',
      value: cell(.text, text: title),
    ),
    if (due != null) ...[
      BridgeFieldCell(
        field: 'status',
        value: cell(.select, text: 'open'),
      ),
      BridgeFieldCell(
        field: 'due',
        value: cell(.date, text: due),
      ),
    ],
  ],
  computed: const [],
);

class TicketKit() extends CoreKit {
  this : super(statusBar: true);

  late String tickets;
  late String epics;
  Map<String, String> _written = const {};

  BridgeRowPage placeOf(String row) => core
      .now(
        (bridge) => bridge.query(
          query: query(
            .rowPage,
            block: row.startsWith('t') ? tickets : epics,
            row: id(row),
          ),
        ),
      )
      .rowPage!;

  String pageOf(String row) => placeOf(row).page;

  @override
  Future<void> add(List<Part> parts) async {
    await super.add(parts);
    tickets = blockAt(0);
    epics = blockAt(1);
    change(
      mutation(.setFieldLink, block: tickets, field: id('epic'), link: epics),
    );
    change(
      mutation(
        .linkRow,
        block: tickets,
        row: id('t1'),
        field: id('epic'),
        link: id('e1'),
        on: true,
      ),
    );
    for (final MapEntry(key: row, value: text) in _written.entries) {
      change(mutation(.addSection, page: pageOf(row), text: text));
    }
  }

  Future<void> showTickets(
    WidgetTester tester, {
    BridgeLayout layout = .table,
    Map<String, String> written = const {},
    bool numbered = false,
  }) async {
    _written = written;
    final due = DateTime.now().toIso8601String().substring(0, 10);
    await show(tester, [
      TablePart(
        name: 'Tickets',
        fields: [
          if (numbered) _field('id', 'ID', .id, prefix: 'APP'),
          _field('title', 'Title', .text),
          _field('status', 'Status', .select, options: const [_open, _done]),
          _field('due', 'Due', .date),
          _field('epic', 'Epic', .link),
        ],
        [
          _row('t1', 'CSV export breaks', due: due),
          _row('t2', 'Quotes are lost', due: due),
        ],
      ),
      TablePart(
        name: 'Epics',
        fields: [
          _field('title', 'Title', .text),
          _field('goal', 'Goal', .text),
        ],
        [_row('e1', 'Reliable exports')],
      ),
    ]);
    if (layout != .table) {
      final view = views.first;
      change(
        mutation(
          .setTabLayout,
          page: page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: layout,
        ),
      );
      await tester.pumpAndSettle();
    }
  }

  Future<void> openRow(WidgetTester tester, String table, String row) async {
    await workspace.openRow(table, id(row));
    await tester.pumpAndSettle();
  }

  String titleShown(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('page-title')))
      .controller!
      .text;

  Finder gridCell(String row, String field) =>
      find.byKey(ValueKey('cell ${id(row)} ${id(field)}'));
}

final rowPageMark = find.byTooltip('Has a Page');
