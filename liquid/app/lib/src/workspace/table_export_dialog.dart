import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../downloads_folder.dart';
import '../format.dart';
import '../reveal_file.dart';
import '../rust/api/table_files.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'workspace_state.dart';

typedef ExportedView = ({String name, BridgeNamedRange cells});

typedef _Exports = ({BridgeTableExport? view, BridgeTableExport? whole});

Future<void> exportTable(
  BuildContext context,
  WorkspaceState state, {
  required String name,
  String? table,
  Future<ExportedView> Function()? view,
}) async {
  final workspace = state.workspace;
  Future<BridgeTableExport> export(BridgeNamedRange cells) =>
      workspace.exportCells(range: cells.range, names: cells.names);
  String? viewName;
  Future<_Exports> load() async {
    await state.settled;
    final shown = await view?.call();
    viewName = shown?.name;
    return (
      view: shown == null ? null : await export(shown.cells),
      whole: table == null
          ? null
          : await export(await workspace.wholeTable(table: table)),
    );
  }

  void failed(Object error) =>
      state.report('Liquid did not export “$name”: $error');
  final chosen = await showDialog<({String file, BridgeTableExport export})>(
    context: context,
    builder: (_) => LoadedDialog(
      title: 'Export “$name”',
      load: load(),
      onError: failed,
      builder: (_, exports) => TableExportDialog(
        name: name,
        viewName: viewName,
        view: exports.view,
        whole: exports.whole,
      ),
    ),
  );
  if (chosen == null) return;
  try {
    final kept = await bytesToDownloads(chosen.file, chosen.export.bytes);
    final rows = counted(chosen.export.rows, 'row');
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

class const TableExportDialog({
  super.key,
  required final String name,
  final String? viewName,
  final BridgeTableExport? view,
  final BridgeTableExport? whole,
}) extends StatefulWidget {
  @override
  State<TableExportDialog> createState() => _TableExportDialogState();
}

class _TableExportDialogState() extends State<TableExportDialog> {
  late bool _whole = widget.view == null;

  BridgeTableExport get _export => (_whole ? widget.whole : widget.view)!;

  String get _file {
    final name = _whole || widget.viewName == null
        ? widget.name
        : '${widget.name}, ${widget.viewName}';
    return '${name.replaceAll(RegExp(r'[/\\]'), '-')}.csv';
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
              Navigator.of(context).pop((file: _file, export: _export)),
        ),
      ],
      children: [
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
                  label: switch (widget.viewName) {
                    final name? => 'The View “$name”',
                    null => 'The View',
                  },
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
        Text('As a .csv file in Downloads.', style: muted),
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
