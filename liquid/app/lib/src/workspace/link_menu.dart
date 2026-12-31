import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/icons.dart';
import 'lookup.dart';
import 'pending_setup.dart';
import 'table_data.dart';
import 'workspace_state.dart';

typedef LinkedTo = ({String id, String name, String? shownId});

Future<List<LinkedTo>> linkedTo(
  TableData data,
  String table,
  String typed, {
  int start = 0,
}) async {
  final search = typed.trim();
  final database = (await data.read(query(.database, block: table))).database;
  final rows = (await data.read(
    query(
      .rows,
      block: table,
      start: start,
      limit: linkPage,
      search: search.isEmpty ? null : search,
    ),
  )).rows;
  final title = database?.fields.title?.id;
  return [
    for (final row in rows)
      (
        id: row.id,
        name: title == null ? '' : cellOf(row, title)?.text ?? '',
        shownId: shownIdOf(row),
      ),
  ];
}

const linkPage = 200;

class const LinkMenu({
  super.key,
  required final TableData data,
  required final BridgeField field,
  required final BridgeRow row,
  required final VoidCallback done,
}) extends StatefulWidget {
  @override
  State<LinkMenu> createState() => _LinkMenuState();
}

class _LinkMenuState() extends State<LinkMenu> {
  late String? _table = widget.field.link;
  var _reads = 0;
  ({String typed, List<LinkedTo> rows, bool more})? _read;

  PendingSetup<BridgeCell?> get _cell =>
      widget.data.cell(widget.row, widget.field.id);
  List<BridgeLinkedRow> get _links => _cell.value?.links ?? const [];

  Future<Found> _tables(String typed) async {
    final words = searchWords(typed);
    final tables = (await widget.data.read(query(.tables))).tables;
    return Found(heading: 'Link to a table', [
      for (final table in _offered(tables))
        if (holdsWords(table.name, words))
          MenuRow(
            key: ValueKey('link choice ${table.id}'),
            label: table.name,
            detail: widget.data.views.state.tablePath(table),
            onTap: () => _chooseTable(table.id),
          ),
    ]);
  }

  Iterable<BridgeTable> _offered(List<BridgeTable> tables) {
    final own = tables.byId(widget.data.block)?.template;
    return tables.where(
      (known) => known.template == null || known.template == own,
    );
  }

  Future<Found> _load(
    String table,
    String typed, [
    List<LinkedTo> before = const [],
  ]) async {
    final read = ++_reads;
    final rows = await linkedTo(
      widget.data,
      table,
      typed,
      start: before.length,
    );
    if (read != _reads) return const Found([]);
    _read = (
      typed: typed,
      rows: [...before, ...rows],
      more: rows.length == linkPage,
    );
    return _rows(table, typed);
  }

  Found _rows(String table, String typed) {
    final read = _read;
    if (read == null || read.typed != typed) {
      return .later(() => _load(table, typed));
    }
    final chosen = {for (final link in _links) link.id};
    return Found(
      heading: widget.field.several ? 'Linked rows' : 'Linked row',
      [for (final row in read.rows) _row(row, chosen)],
      last: [
        if (read.rows.isNotEmpty) const MenuDivider(),
        MenuRow(
          icon: LucideIcons.arrowLeftRight,
          label: 'Change table…',
          onTap: () => _choose(null),
        ),
      ],
      more: read.more ? () => _load(table, typed, read.rows) : null,
    );
  }

  MenuRow _row(LinkedTo row, Set<String> chosen) => MenuRow(
    key: ValueKey('link choice ${row.id}'),
    lead: row.shownId,
    label: row.name,
    checked: chosen.contains(row.id),
    onTap: () => _toggle(row.id, row.name, row.shownId),
  );

  void _choose(String? table) => setState(() {
    _table = table;
    _read = null;
  });

  void _chooseTable(String table) {
    _choose(table);
    widget.data
        .write(
          widget.data.change(
            .setFieldLink,
            field: widget.field.id,
            link: table,
          ),
        )
        .ignore();
  }

  void _toggle(String id, String name, String? shownId) {
    final (data, links) = (widget.data, _links);
    final left = links.where((link) => link.id != id).toList();
    final on = left.length == links.length;
    final others = widget.field.several ? left : const <BridgeLinkedRow>[];
    final change = data.change(
      .linkRow,
      row: widget.row.id,
      field: widget.field.id,
      link: id,
      on: on,
    );
    final shown = BridgeCell(
      kind: .links,
      number: 0,
      checked: false,
      files: const [],
      links: [
        ...others,
        if (on) BridgeLinkedRow(id: id, name: name, shownId: shownId),
      ],
    );
    _cell
        .edit(
          (_) => shown,
          (_) => data.views.write(change, const [], shouldReport: unreported),
        )
        .onError((Object _, _) {})
        .whenComplete(_changed);
    widget.field.several ? _changed() : widget.done();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final table = _table;
    return FloatingPanel(
      width: 280,
      constraints: const BoxConstraints(maxHeight: 320),
      child: SearchMenu(
        key: ValueKey(table),
        searchKey: const Key('link search'),
        hint: table == null ? 'Find a Table' : 'Find a row',
        empty: table == null ? 'No Tables yet' : 'No rows yet',
        onClose: widget.done,
        find: (typed) =>
            table == null ? .later(() => _tables(typed)) : _rows(table, typed),
      ),
    );
  }
}
