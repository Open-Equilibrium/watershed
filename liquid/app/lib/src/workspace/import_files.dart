import 'dart:async';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../drop_hint.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'lookup.dart';
import 'section/section_links.dart' show pageLink;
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

Future<void> Function(BuildContext context)? _refuse(
  WorkspaceState state,
  List<String> others, {
  required String none,
  required String Function(String files) request,
}) {
  final books = [
    for (final path in others)
      if (_ends(path, _books)) path,
  ];
  if (books.isEmpty) {
    if (others.isNotEmpty) state.inform(none);
    return null;
  }
  final named = books.length == 1
      ? '“${_name(books.single)}”'
      : counted(books.length, 'file');
  final ask = state.agentAnswers() ? state.askLiquid : null;
  if (ask == null) {
    state.inform('Liquid reads .csv. Save $named as .csv, then import again.');
    return null;
  }
  return (shownIn) async {
    final chosen = await showOwnedDialog<bool>(
      context: shownIn,
      builder: (context) => ActionDialog(
        key: const Key('import by agent'),
        title: 'Liquid does not read $named itself',
        actions: [
          PrimaryButton(
            key: const Key('import ask'),
            label: 'Ask an agent to import',
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: [
          Text(
            'An agent can import it. $readByAgent',
            style: compactStyle(context.ws.text),
          ),
          Text(
            'Without an agent, save it as .csv, then import again.',
            style: compactStyle(context.ws.textMuted),
          ),
        ],
      ),
    );
    if (chosen ?? false) ask(request(books.join(', ')));
  };
}

String _importRequest(String goal, {required bool tables}) =>
    '$goal\n\n'
    'Convert it to .csv with a script and import that. Never retype values, '
    'and do not change the file.\n'
    '${tables ? 'Make one Table for each table in the file. ' : ''}'
    'Leave out titles, subtotals, totals and hidden sheets, give a merged '
    'cell’s value to every row it covers, and take the saved results of '
    'formulas.\n'
    'Then read the ${tables ? 'Tables' : 'Table'} back with a script and '
    'compare the number of rows, the sums and the texts with the file.\n'
    'Tell me what you imported and what you left out: hidden sheets, '
    'subtotals, formulas, error values and anything you were not sure of. Ask '
    'me first only if the meaning is unclear.';

String _placeOf(WorkspaceState state, String area, String? page) {
  if (page == null) {
    final name = state.areas.value.byId(area)?.name ?? '';
    return 'my Area “$name” (ID $area)';
  }
  final title = titled(state.titleOf(page)).replaceAll(RegExp(r'[\[\]]'), '');
  return 'my Page [$title]($pageLink$page)';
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
  final shownIn = Navigator.of(context).context;
  final offer = _refuse(
    state,
    others,
    none:
        'Only Markdown files, folders of them and .csv files can be imported.',
    request: (files) => _importRequest(
      'Bring this spreadsheet into Liquid as Tables, in '
      '${_placeOf(state, area, page ?? parent)}: $files',
      tables: true,
    ),
  );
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
  if (shownIn.mounted) await offer?.call(shownIn);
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
  final shownIn = Navigator.of(context).context;
  final offer = _refuse(
    state,
    others,
    none: 'Only .csv files add rows to a Table.',
    request: (files) => _importRequest(
      'Add the rows of this spreadsheet to my Table “${titled(table.name)}” '
      'in Liquid, without doubles: $files',
      tables: false,
    ),
  );
  if (tables.isNotEmpty) {
    await importTables(context, state, paths: tables, into: table);
  }
  if (shownIn.mounted) await offer?.call(shownIn);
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
