import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'link_cells.dart';
import 'pending_setup.dart';
import 'table_data.dart';
import 'workspace_state.dart';

class LinkMenu extends StatefulWidget {
  const LinkMenu({
    super.key,
    required this.data,
    required this.field,
    required this.row,
    required this.done,
  });

  final TableData data;
  final BridgeField field;
  final BridgeRow row;
  final VoidCallback done;

  @override
  State<LinkMenu> createState() => _LinkMenuState();
}

class _LinkMenuState extends State<LinkMenu> {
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
            for (final known in (await widget.data.read(
              query(BridgeQueryKind.tables),
            )).tables)
              (id: known.id, name: known.name),
          ]
        : await _rows(table);
    for (final choice in choices) {
      _names[choice.id] = choice.name;
    }
    if (mounted) setState(() => _choices = choices);
  }

  Future<List<LinkChoice>> _rows(String table) async {
    final first = (await widget.data.read(
      query(BridgeQueryKind.database, block: table),
    )).database?.fields.firstOrNull;
    final rows = (await widget.data.read(
      query(BridgeQueryKind.rows, block: table, limit: 200),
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
            BridgeMutationKind.setFieldLink,
            field: widget.field.id,
            link: table,
          ),
        )
        .ignore();
    unawaited(_load());
  }

  void _toggle(String id) {
    final (data, links) = (widget.data, _links);
    final left = links.where((link) => link.id != id).toList();
    final on = left.length == links.length;
    final others = widget.field.several ? left : const <BridgeLinkedRow>[];
    final change = data.change(
      BridgeMutationKind.linkRow,
      row: widget.row.id,
      field: widget.field.id,
      link: id,
      on: on,
    );
    final shown = BridgeCell(
      kind: BridgeCellKind.links,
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
    widget.field.several ? _changed() : widget.done();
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
      heading: !linked
          ? 'Link to a table'
          : widget.field.several
          ? 'Linked rows'
          : 'Linked row',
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
