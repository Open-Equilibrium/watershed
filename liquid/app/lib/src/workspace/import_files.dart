import 'dart:async';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../drop_hint.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import 'lookup.dart';
import 'table_import.dart';
import 'workspace_state.dart';

const _markdown = ['.md', '.markdown'];
const _tables = ['.csv', '.tsv'];
const _books = ['.xlsx', '.xls', '.xlsm', '.ods', '.numbers'];

bool _ends(String path, List<String> endings) =>
    endings.any(path.toLowerCase().endsWith);

bool onlyTables(List<String> paths) =>
    paths.isNotEmpty && paths.every((path) => _ends(path, _tables));

String _name(String path) => path.split(Platform.pathSeparator).last;

String? _refused(List<String> others, {required bool pages}) {
  final book = others.where((path) => _ends(path, _books)).firstOrNull;
  if (book != null) {
    return 'Liquid reads .csv. Save “${_name(book)}” as .csv, then import '
        'again.';
  }
  if (others.isEmpty) return null;
  return pages
      ? 'Only Markdown files, folders of them and .csv files can be imported.'
      : 'Only .csv files add rows to a Table.';
}

Future<void> importFiles(
  BuildContext context,
  WorkspaceState state, {
  required List<String> paths,
  required String area,
  String? parent,
  String? page,
  bool Function()? here,
}) async {
  final pages = <String>[];
  final tables = <String>[];
  final others = <String>[];
  for (final path in paths) {
    final kind = _ends(path, _tables)
        ? tables
        : _ends(path, _markdown) || FileSystemEntity.isDirectorySync(path)
        ? pages
        : others;
    kind.add(path);
  }
  if (_refused(others, pages: true) case final told?) state.inform(told);
  await Future.wait([
    if (pages.isNotEmpty)
      state.importMarkdown(area, parent: parent, paths: pages, here: here),
    if (tables.isNotEmpty)
      importTables(
        context,
        state,
        paths: tables,
        target: (area: area, parent: parent, page: page),
        here: here,
      ),
  ]);
}

Future<void> pickImport(
  BuildContext context,
  WorkspaceState state, {
  required String area,
  String? parent,
  String? page,
  bool Function()? here,
}) async {
  final paths = await SourcePlatform.pick(multiple: true);
  if (paths.isEmpty || !context.mounted) return;
  await importFiles(
    context,
    state,
    paths: paths,
    area: area,
    parent: parent,
    page: page,
    here: here,
  );
}

Future<void> importRows(
  BuildContext context,
  WorkspaceState state, {
  required BridgeTable table,
  required List<String> paths,
}) async {
  final tables = [
    for (final path in paths)
      if (_ends(path, _tables)) path,
  ];
  final others = [
    for (final path in paths)
      if (!tables.contains(path)) path,
  ];
  if (_refused(others, pages: false) case final told?) state.inform(told);
  if (tables.isEmpty) return;
  await importTables(context, state, paths: tables, into: table);
}

Future<void> pickRows(
  BuildContext context,
  WorkspaceState state,
  BridgeTable table,
) async {
  final paths = await SourcePlatform.pick(multiple: true);
  if (paths.isEmpty || !context.mounted) return;
  await importRows(context, state, table: table, paths: paths);
}

class const ImportDrop({
  super.key,
  required final WorkspaceState state,
  required final String area,
  required final ValueChanged<bool> onOver,
  final String? parent,
  final String? page,
  final bool Function()? here,
  final bool enabled = true,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DropTarget(
    enable: enabled && DropScope.accepts(context),
    onDragEntered: (_) => onOver(true),
    onDragExited: (_) => DropScope.exit(context, () => onOver(false)),
    onDragDone: (details) => unawaited(
      importFiles(
        context,
        state,
        paths: [for (final item in details.files) item.path],
        area: area,
        parent: parent,
        page: page,
        here: here,
      ),
    ),
    child: child,
  );
}

class const RowsDrop({
  super.key,
  required final WorkspaceState state,
  required final BridgeTable? table,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<RowsDrop> createState() => _RowsDropState();
}

class _RowsDropState() extends State<RowsDrop> {
  var _over = false;

  @override
  Widget build(BuildContext context) {
    final table = DropScope.accepts(context) ? widget.table : null;
    return DropTarget(
      enable: table != null,
      onDragEntered: (_) => setState(() => _over = true),
      onDragExited: (_) =>
          DropScope.exit(context, () => setState(() => _over = false)),
      onDragDone: (details) => unawaited(
        importRows(
          context,
          widget.state,
          table: table!,
          paths: [for (final item in details.files) item.path],
        ),
      ),
      child: Stack(
        fit: .expand,
        children: [
          widget.child,
          if (_over && table != null)
            DropHint(
              icon: LucideIcons.table,
              text: 'Drop to add rows to “${titled(table.name)}”',
            ),
        ],
      ),
    );
  }
}
