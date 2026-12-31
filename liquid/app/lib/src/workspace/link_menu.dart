import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'link_cells.dart';
import 'lookup.dart';
import 'pending_setup.dart';
import 'table_data.dart';
import 'workspace_state.dart';

Future<List<LinkChoice>> linkChoices(
  TableData data,
  String table,
  String search,
) async {
  final database = (await data.read(query(.database, block: table))).database;
  final rows = (await data.read(
    query(
      .rows,
      block: table,
      limit: 200,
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
  final _known = <String, LinkChoice>{};
  var _search = '';
  var _reads = 0;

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
    final read = ++_reads;
    final choices = table == null
        ? [
            for (final known in _offered(
              (await widget.data.read(query(.tables))).tables,
            ))
              (
                id: known.id,
                name: known.name,
                shownId: widget.data.views.state.tablePath(known),
              ),
          ]
        : await linkChoices(widget.data, table, _search);
    for (final choice in choices) {
      _known[choice.id] = choice;
    }
    if (mounted && read == _reads) setState(() => _choices = choices);
  }

  Iterable<BridgeTable> _offered(List<BridgeTable> tables) {
    final own = tables.byId(widget.data.block)?.template;
    return tables.where(
      (known) => known.template == null || known.template == own,
    );
  }

  void _chooseTable(String table) {
    _table = table;
    _choices = null;
    _search = '';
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
        if (on)
          BridgeLinkedRow(
            id: id,
            name: _known[id]?.name ?? '',
            shownId: _known[id]?.shownId,
          ),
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
      key: ValueKey(_table),
      onClose: widget.done,
      onSearch: linked
          ? (text) {
              _search = text.trim();
              unawaited(_load());
            }
          : null,
      onChangeTable: linked
          ? () {
              _table = null;
              _search = '';
              setState(() => _choices = null);
              unawaited(_load());
            }
          : null,
    );
  }
}
