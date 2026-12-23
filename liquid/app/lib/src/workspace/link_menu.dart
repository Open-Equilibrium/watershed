import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'link_cells.dart';
import 'lookup.dart';
import 'pending_setup.dart';
import 'table_data.dart';
import 'workspace_state.dart';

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
  final _names = <String, String>{};

  PendingSetup<BridgeCell?> get _cell =>
      widget.data.cell(widget.row, widget.field.id);
  List<BridgeLinkedRow> get _links => _cell.value?.links ?? const [];
  List<LinkChoice>? _choices;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final table = _table;
    final choices = table == null
        ? [
            for (final known in _offered(
              (await widget.data.read(query(.tables))).tables,
            ))
              (id: known.id, name: known.name),
          ]
        : await _rows(table);
    for (final choice in choices) {
      _names[choice.id] = choice.name;
    }
    if (mounted) setState(() => _choices = choices);
  }

  Iterable<BridgeTable> _offered(List<BridgeTable> tables) {
    final own = tables.byId(widget.data.block)?.template;
    return tables.where(
      (known) => known.template == null || known.template == own,
    );
  }

  Future<List<LinkChoice>> _rows(String table) async {
    final first = (await widget.data.read(query(.database, block: table)))
        .database
        ?.fields
        .firstOrNull;
    final rows = (await widget.data.read(
      query(.rows, block: table, limit: 200),
    )).rows;
    return [
      for (final row in rows)
        (
          id: row.id,
          name:
              row.cells
                  .where((cell) => cell.field == first?.id)
                  .firstOrNull
                  ?.value
                  .text ??
              '',
        ),
    ];
  }

  void _chooseTable(String table) {
    _table = table;
    _choices = null;
    widget.data
        .write(
          widget.data.change(
            .setFieldLink,
            field: widget.field.id,
            link: table,
          ),
        )
        .ignore();
    unawaited(_load());
  }

  void _toggle(String id) {
    final (data, links) = (widget.data, _links);
    final others = links.where((link) => link.id != id).toList();
    final on = others.length == links.length;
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
        if (on) BridgeLinkedRow(id: id, name: _names[id] ?? ''),
      ],
    );
    _cell
        .edit(
          (_) => shown,
          (_) => data.views.write(change, const [], shouldReport: unreported),
        )
        .onError((Object _, _) {})
        .whenComplete(_changed);
    _changed();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final choices = _choices;
    if (choices == null) return const SizedBox(width: 280, height: 40);
    final linked = _table != null;
    return LinkPicker(
      heading: linked ? 'Linked rows' : 'Link to a table',
      choices: choices,
      chosen: linked ? {for (final link in _links) link.id} : const {},
      onChoose: (id) {
        if (linked) {
          _toggle(id);
        } else {
          _chooseTable(id);
        }
      },
      onChangeTable: linked
          ? () {
              _table = null;
              setState(() => _choices = null);
              unawaited(_load());
            }
          : null,
    );
  }
}
