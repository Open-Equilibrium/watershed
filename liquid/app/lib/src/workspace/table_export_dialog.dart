import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../downloads_folder.dart';
import '../format.dart';
import '../reveal_file.dart';
import '../rust/api/table_files.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'same_content.dart';
import 'workspace_state.dart';

typedef ExportedView = ({String name, BridgeNamedRange cells});

typedef _Choice = ({String file, bool whole, bool excel});

typedef _Exports = ({BridgeTableExport? view, BridgeTableExport? whole});

Future<void> exportTable(
  BuildContext context,
  WorkspaceState state, {
  required String name,
  String? table,
  Future<ExportedView> Function()? view,
}) async {
  final workspace = state.workspace;
  Future<String?> save(String fileName, BridgeTableExport export) async {
    try {
      return await bytesToDownloads(fileName, export.bytes);
    } on Object {
      const problem =
          'Liquid did not export the file. It could not save it in Downloads.';
      if (!context.mounted) {
        state.report(problem);
        return null;
      }
      if (!await confirmAction(
        context,
        title: problem,
        action: 'Choose folder…',
      )) {
        return null;
      }
    }
    try {
      final folder = await SourcePlatform.pickFolder();
      if (folder == null) return null;
      final file = File('$folder/$fileName');
      await file.create(exclusive: true);
      try {
        return (await file.writeAsBytes(export.bytes, flush: true)).path;
      } on FileSystemException {
        await file.delete();
        rethrow;
      }
    } on PathExistsException {
      state.report(
        'A file with that name already exists. Choose another folder.',
      );
    } on Object {
      state.report('Liquid could not save the export in that folder.');
    }
    return null;
  }

  BridgeNamedRange? viewCells, wholeCells;
  Future<BridgeTableExport> preview(BridgeNamedRange cells) => workspace
      .exportCells(range: cells.range, names: cells.names, preview: true);
  String? viewName;
  Future<_Exports> load() async {
    await state.settled;
    final shown = await view?.call();
    viewName = shown?.name;
    viewCells = shown?.cells;
    wholeCells = table == null
        ? null
        : await workspace.wholeTable(table: table);
    return (
      view: viewCells == null ? null : await preview(viewCells!),
      whole: wholeCells == null ? null : await preview(wholeCells!),
    );
  }

  void failed(Object error) =>
      state.report('Liquid did not export “$name”: $error');
  _Choice? previous;
  while (true) {
    if (!context.mounted) return;
    late final loading = load();
    final chosen = await showDialog<_Choice>(
      context: context,
      builder: (_) => LoadedDialog(
        title: 'Export “$name”',
        load: loading,
        onError: failed,
        builder: (_, exports) => _TableExportDialog(
          name: name,
          viewName: viewName,
          view: exports.view,
          whole: exports.whole,
          previous: previous,
        ),
      ),
    );
    if (chosen == null) return;
    try {
      await state.settled;
      final cells = chosen.whole
          ? await workspace.wholeTable(table: table!)
          : (await view!()).cells;
      if (!sameContent(cells, chosen.whole ? wholeCells : viewCells)) {
        previous = chosen;
        continue;
      }
      final export = await workspace.exportCells(
        range: cells.range,
        names: cells.names,
        preview: false,
        sheet: chosen.excel ? (chosen.whole ? name : viewName ?? name) : null,
      );
      final kept = await save(chosen.file, export);
      if (kept == null) return;
      final rows = counted(export.rows, 'row');
      state.inform(
        'Exported $rows to “${kept.split(Platform.pathSeparator).last}”',
        open: () => unawaited(_reveal(state, kept)),
        openLabel: revealLabel,
      );
    } on Object catch (error) {
      failed(error);
    }
    return;
  }
}

Future<void> _reveal(WorkspaceState state, String path) async {
  if (await revealFile(path) case final failure?) {
    state.report('Liquid could not show “$path”: $failure');
  }
}

class const _TableExportDialog({
  required final String name,
  final String? viewName,
  final BridgeTableExport? view,
  final BridgeTableExport? whole,
  final _Choice? previous,
}) extends StatefulWidget {
  @override
  State<_TableExportDialog> createState() => _TableExportDialogState();
}

class _TableExportDialogState() extends State<_TableExportDialog> {
  late bool _excel = widget.previous?.excel ?? true;
  late bool _whole = widget.previous?.whole ?? widget.whole != null;

  BridgeTableExport get _export => (_whole ? widget.whole : widget.view)!;

  String get _file {
    final name = _whole || widget.viewName == null
        ? widget.name
        : '${widget.name}, ${widget.viewName}';
    var stem = name
        .replaceAll(RegExp(r'[<>:"/\\|?*\x00-\x1f]'), '-')
        .replaceAll(RegExp(r'^[.\s]+|[.\s]+$'), '');
    if (stem.isEmpty) stem = 'Table';
    if (RegExp(
      r'^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³]|conin\$|conout\$)\s*(\.|$)',
      caseSensitive: false,
    ).hasMatch(stem)) {
      stem = '_$stem';
    }
    return '$stem.${_excel ? 'xlsx' : 'csv'}';
  }

  void _choose(bool? whole) => setState(() => _whole = whole ?? _whole);

  Widget _option(
    BuildContext context, {
    required bool whole,
    required String label,
    required String told,
  }) {
    final ws = context.ws;
    return MergeSemantics(
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onTap: () => _choose(whole),
        child: Row(
          children: [
            Radio<bool>(value: whole),
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(label, style: compactStyle(ws.text)),
                  Text(told, style: smallStyle(ws.textMuted)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  String _size(BridgeTableExport export) =>
      '${counted(export.rows, 'row')}, ${counted(export.fields, 'field')}';

  String? get _stays {
    final BridgeTableExport(:pages, :files) = _export;
    final left = [
      if (pages > 0) 'the text of ${counted(pages, 'row Page')}',
      if (files > 0) 'the content of ${counted(files, 'file')}',
    ];
    if (left.isEmpty) return null;
    return '${capitalized(joinedWithAnd(left))} '
        '${left.length == 1 ? 'stays' : 'stay'} in Liquid.';
  }

  @override
  Widget build(BuildContext context) {
    final muted = compactStyle(context.ws.textMuted);
    return ActionDialog(
      key: const Key('table export dialog'),
      title: 'Export “${widget.name}”',
      actions: [
        PrimaryButton(
          key: const Key('export table'),
          label: 'Export',
          onPressed: () =>
              Navigator.of(context)
                  .pop((file: _file, whole: _whole, excel: _excel)),
        ),
      ],
      children: [
        if (widget.previous != null)
          const Text('The rows or fields changed. Check the export again.'),
        RadioGroup<bool>(
          groupValue: _whole,
          onChanged: _choose,
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              if (widget.view case final view?)
                _option(
                  context,
                  whole: false,
                  label: 'Shown rows',
                  told: '${_size(view)}, in this order',
                ),
              if (widget.whole case final whole?)
                _option(
                  context,
                  whole: true,
                  label: 'The whole Table',
                  told: _size(whole),
                ),
            ],
          ),
        ),
        Wrap(
          spacing: 12,
          runSpacing: 8,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Segments<bool>(
              options: const [(true, 'Excel (.xlsx)'), (false, 'CSV (.csv)')],
              selected: _excel,
              onSelect: (value) => setState(() => _excel = value),
            ),
            Text('Saved in Downloads.', style: muted),
          ],
        ),
        if (_export.otherZones > 0)
          Text(
            "${counted(_export.otherZones, 'time')} ${_export.otherZones == 1 ? 'is' : 'are'} in another time zone. The zone is left out.",
            style: muted,
          ),
        if (_stays case final told?) Text(told, style: muted),
      ],
    );
  }
}
