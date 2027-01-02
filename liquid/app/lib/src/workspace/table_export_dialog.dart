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

typedef _Preview = ({ExportedView source, BridgeTableExport info});
typedef _Exports = ({_Preview? view, _Preview? whole});
typedef _Choice = ({String file, String? sheet, _Preview confirmed});

bool _sameInfo(BridgeTableExport a, BridgeTableExport b) =>
    a.rows == b.rows &&
    a.fields == b.fields &&
    a.otherZones == b.otherZones &&
    a.pages == b.pages &&
    a.files == b.files;

const _changed = 'The rows or fields changed. Check the export again.';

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

  Future<ExportedView> all() async =>
      (name: name, cells: await workspace.wholeTable(table: table!));

  Future<_Preview> preview(ExportedView source) async => (
    source: source,
    info: await workspace.exportCells(
      range: source.cells.range,
      names: source.cells.names,
      preview: true,
    ),
  );

  Future<_Exports> load() async {
    await state.settled;
    return (
      view: view == null ? null : await preview(await view()),
      whole: table == null ? null : await preview(await all()),
    );
  }

  Future<_Preview?> check(bool whole, ModalRoute<dynamic> route) async {
    await state.settled;
    final current = whole ? await all() : await view!();
    if (!route.isCurrent) return null;
    return preview(current);
  }

  void failed(Object error) => state.report(
    error == 'not found' ? _changed : 'Liquid did not export “$name”: $error',
  );
  late final loading = load();
  final chosen = await showDialog<_Choice>(
    context: context,
    builder: (_) => LoadedDialog(
      title: 'Export “$name”',
      load: loading,
      onError: failed,
      builder: (_, exports) => _TableExportDialog(
        name: name,
        initial: exports,
        check: check,
        failed: failed,
      ),
    ),
  );
  if (chosen == null) return;
  try {
    final cells = chosen.confirmed.source.cells;
    final export = await workspace.exportCells(
      range: cells.range,
      names: cells.names,
      preview: false,
      sheet: chosen.sheet,
    );
    if (!_sameInfo(export, chosen.confirmed.info)) {
      state.report(_changed);
      return;
    }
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
}

Future<void> _reveal(WorkspaceState state, String path) async {
  if (await revealFile(path) case final failure?) {
    state.report('Liquid could not show “$path”: $failure');
  }
}

class const _TableExportDialog({
  required final String name,
  required final _Exports initial,
  required final Future<_Preview?> Function(bool, ModalRoute<dynamic>) check,
  required final void Function(Object) failed,
}) extends StatefulWidget {
  @override
  State<_TableExportDialog> createState() => _TableExportDialogState();
}

class _TableExportDialogState() extends State<_TableExportDialog> {
  bool _excel = true;
  bool _checking = false;
  late bool _whole = widget.initial.whole != null;
  _Exports? _updated;
  _Exports get _shown => _updated ?? widget.initial;
  _Preview get _selected => (_whole ? _shown.whole : _shown.view)!;
  BridgeTableExport get _export => _selected.info;

  Future<void> _confirm() async {
    if (_checking) return;
    final route = ModalRoute.of(context)!;
    final whole = _whole, excel = _excel;
    final confirmed = _selected;
    setState(() => _checking = true);
    try {
      final current = await widget.check(whole, route);
      if (!mounted || !route.isCurrent || current == null) return;
      if (!sameContent(current.source.cells, confirmed.source.cells) ||
          !_sameInfo(current.info, confirmed.info)) {
        setState(
          () => _updated = whole
              ? (whole: current, view: _shown.view)
              : (whole: _shown.whole, view: current),
        );
      } else if (whole == _whole && excel == _excel) {
        Navigator.of(context).pop((
          file: _file,
          sheet: excel ? confirmed.source.name : null,
          confirmed: confirmed,
        ));
      }
    } on Object catch (error) {
      if (mounted && route.isCurrent) widget.failed(error);
    } finally {
      if (mounted && route.isCurrent) setState(() => _checking = false);
    }
  }

  String get _file {
    final name = _whole
        ? widget.name
        : '${widget.name}, ${_selected.source.name}';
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
          onPressed: _checking ? null : () => unawaited(_confirm()),
          disabledReason: 'Checking rows and fields…',
        ),
      ],
      children: [
        if (_updated != null) const Text(_changed),
        RadioGroup<bool>(
          groupValue: _whole,
          onChanged: _choose,
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              if (_shown.view case final view?)
                _option(
                  context,
                  whole: false,
                  label: 'Shown rows',
                  told: '${_size(view.info)}, in this order',
                ),
              if (_shown.whole case final whole?)
                _option(
                  context,
                  whole: true,
                  label: 'The whole Table',
                  told: _size(whole.info),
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
