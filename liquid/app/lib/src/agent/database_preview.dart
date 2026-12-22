import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/file_database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_find.dart';
import 'file_preview.dart';
import 'rows_table.dart';

const databasePageRows = 50;

bool isDatabase(String path) {
  final lower = path.toLowerCase();
  return ['.sqlite', '.sqlite3', '.db'].any(lower.endsWith);
}

class DatabasePreview extends StatefulWidget {
  const DatabasePreview({
    super.key,
    required this.name,
    required this.open,
    required this.find,
  });

  final String name;
  final Future<FileDatabase> Function() open;
  final FileFind find;

  @override
  State<DatabasePreview> createState() => _DatabasePreviewState();
}

class _DatabasePreviewState extends State<DatabasePreview> {
  FileDatabase? _database;
  late final BridgeDatabaseContents _contents;
  Object? _error;
  BridgeDatabaseRows? _rows;
  var _table = 0;
  var _page = 0;
  var _asked = 0;

  @override
  void initState() {
    super.initState();
    _open();
  }

  @override
  void dispose() {
    _database?.dispose();
    super.dispose();
  }

  Future<void> _open() async {
    try {
      final database = await widget.open();
      if (!mounted) return database.dispose();
      setState(() {
        _contents = database.contents();
        _database = database;
      });
      if (_contents.tables.isNotEmpty) await _show(0, 0);
    } on Object catch (error) {
      if (mounted) setState(() => _error = error);
    }
  }

  Future<void> _show(int table, int page) async {
    final asked = ++_asked;
    setState(() {
      _table = table;
      _page = page;
      _error = null;
    });
    try {
      final rows = await _database!.page(table: table, page: page);
      if (!mounted || asked != _asked) return;
      if (rows.rows.isEmpty) widget.find.clear();
      setState(() => _rows = rows);
    } on Object catch (error) {
      if (!mounted || asked != _asked) return;
      widget.find.clear();
      setState(() {
        _rows = null;
        _error = error;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_database == null) {
      return _error == null
          ? const Center(child: LoadingRow())
          : FailedPreview(_error!);
    }
    final contents = _contents;
    if (contents.tables.isEmpty) {
      return const FailedPreview('This database has no readable tables.');
    }
    final muted = smallStyle(context.ws.textMuted);
    final table = contents.tables[_table];
    final total = table.rows;
    final from = _page * databasePageRows;
    final to = math.min(from + databasePageRows, total);
    final columns = _rows?.columns;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PreviewBar(
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              Flexible(child: _picker(contents.tables)),
              const Spacer(),
              Text(
                total == 0
                    ? '0 of 0'
                    : '${grouped(from + 1)}–${grouped(to)} of ${grouped(total)}',
                style: muted,
              ),
              LiquidIconButton(
                icon: LucideIcons.chevronLeft,
                tooltip: 'Previous rows',
                disabledReason: 'These are the first rows',
                onPressed: _page == 0 ? null : () => _show(_table, _page - 1),
              ),
              LiquidIconButton(
                icon: LucideIcons.chevronRight,
                tooltip: 'Next rows',
                disabledReason: 'These are the last rows',
                onPressed: to >= total ? null : () => _show(_table, _page + 1),
              ),
            ],
          ),
        ),
        PreviewBar(
          child: Text(
            [
              counted(total, 'row'),
              if (columns != null) counted(columns.length, 'column'),
              formatBytes(contents.size),
            ].join(' · '),
            style: muted,
          ),
        ),
        const PreviewNotice(
          'Read-only. Up to 50 columns and 1,024 characters per cell. Blob '
          'contents are omitted.',
        ),
        if (contents.separateLog)
          const PreviewNotice(
            'The latest changes may be missing: this database keeps them in a '
            'separate file until they are merged.',
          ),
        Expanded(child: _shown(muted)),
      ],
    );
  }

  Widget _picker(List<BridgeDatabaseTable> tables) => MenuButton<int>(
    width: 280,
    fromChecked: true,
    entries: (choose) => [
      for (final (index, table) in tables.indexed)
        MenuRow(
          label: _labelled(table),
          checked: index == _table,
          onTap: () => choose(index),
        ),
    ],
    onSelected: (index) => _show(index, 0),
    trigger: (open) => SecondaryButton(
      label: _labelled(tables[_table]),
      icon: LucideIcons.table,
      semanticsLabel: 'Table: ${_labelled(tables[_table])}',
      onPressed: open,
    ),
  );

  static String _labelled(BridgeDatabaseTable table) =>
      '${table.name} (${counted(table.rows, 'row')})';

  Widget _shown(TextStyle muted) {
    if (_error case final error?) return FailedPreview(error);
    final rows = _rows;
    if (rows == null) return const Center(child: LoadingRow());
    if (rows.rows.isEmpty) {
      return Center(child: Text('This table is empty.', style: muted));
    }
    return RowsTable(
      key: ObjectKey(rows),
      name: widget.name,
      rows: [rows.columns, ...rows.rows],
      rowsBefore: _page * databasePageRows,
      find: widget.find,
    );
  }
}
