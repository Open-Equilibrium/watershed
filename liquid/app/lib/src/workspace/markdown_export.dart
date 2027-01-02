import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../confirm.dart';
import '../controls.dart';
import '../save_location.dart';
import '../ticked.dart';
import '../held.dart';
import '../print_files.dart';
import '../rust/api/markdown.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'print_html.dart';
import 'print_page.dart';
import 'table_cells.dart';
import 'table_rows.dart';
import 'workspace_state.dart';

abstract final class ExportPlatform() {
  static bool printing = false;

  static Future<bool> openPrint(File file) async {
    final channel = MethodChannel(
      Platform.isMacOS ? 'liquid/open' : 'liquid/window',
    );
    return await channel.invokeMethod<bool>('printPage', file.path) == true;
  }

  static var saveLocation = chooseSaveLocation;

  static Future<bool> writeFolder(
    String target,
    BridgeExport export,
    Future<bool> Function()? replace,
  ) async {
    final files = <({File file, String text, bool exists})>[];
    for (final item in export.files) {
      final file = File('$target/${item.path}');
      final type = await FileSystemEntity.type(file.path, followLinks: false);
      if (type != FileSystemEntityType.file &&
          type != FileSystemEntityType.notFound) {
        throw FileSystemException('Cannot replace this path', file.path);
      }
      files.add((
        file: file,
        text: item.text,
        exists: type == FileSystemEntityType.file,
      ));
    }
    if (replace != null &&
        files.any((item) => item.exists) &&
        !await replace()) {
      return false;
    }
    for (final parent in files.map((item) => item.file.parent.path).toSet()) {
      await Directory(parent).create(recursive: true);
    }
    final staged = <Directory>[];
    var written = 0;
    try {
      for (final (:file, :text, :exists) in files) {
        final dir = await file.parent.createTemp('.liquid-');
        staged.add(dir);
        await File('${dir.path}/new').writeAsString(text, flush: true);
        if (exists) await file.copy('${dir.path}/old');
      }
      for (final item in files) {
        await File('${staged[written].path}/new').rename(item.file.path);
        written++;
      }
      return true;
    } catch (_) {
      while (written > 0) {
        final (:file, :exists, text: _) = files[--written];
        try {
          if (exists) {
            await File('${staged[written].path}/old').rename(file.path);
          } else {
            await file.delete();
          }
        } on FileSystemException {
          staged.removeAt(written);
        }
      }
      rethrow;
    } finally {
      for (final dir in staged) {
        try {
          await dir.delete(recursive: true);
        } on FileSystemException {
          continue;
        }
      }
    }
  }

  static Future<void> Function(String path, String text) write =
      (path, text) async {
        final file = File(path);
        await file.parent.create(recursive: true);
        await file.writeAsString(text);
      };
}

IconData _icon(BridgeBlockKind kind) => switch (kind) {
  .media => LucideIcons.image,
  .whiteboard => LucideIcons.presentation,
  .chart => LucideIcons.barChart3,
  .calculation => LucideIcons.calculator,
  .conversation => LucideIcons.messagesSquare,
  .embed => LucideIcons.globe,
  _ => LucideIcons.puzzle,
};

String _kind(BridgeBlockKind kind) => switch (kind) {
  .media => 'Media',
  .whiteboard => 'Whiteboard',
  .chart => 'Chart',
  .calculation => 'Calculation',
  .conversation => 'Conversation',
  .embed => 'Embed',
  _ => 'Block',
};

Future<void> exportPage(
  BuildContext context,
  WorkspaceState state,
  String page,
) async {
  final title = state.titleOf(page);
  if (ExportPlatform.printing) {
    state.report('A Page is already being prepared for printing.');
    return;
  }
  final subpages = await showDialog<bool>(
    context: context,
    builder: (_) => ExportDialog(state: state, page: page, title: title),
  );
  if (subpages == null) return;
  try {
    final export = await state.workspace.exportMarkdown(
      page: page,
      subpages: subpages,
    );
    final named = titled(title);
    final folder = subpages && defaultTargetPlatform == .linux;
    final target = folder
        ? await SourcePlatform.pickFolder()
        : await ExportPlatform.saveLocation(subpages ? named : '$named.md');
    if (target == null) return;
    if (subpages) {
      Future<bool> replace() async =>
          context.mounted &&
          await confirmDanger(
            context,
            title: 'Replace existing files in “$target”?',
            text: 'This replaces only files with the same names as the exported Pages.',
            action: 'Replace',
            cancelFirst: true,
          );
      if (!await ExportPlatform.writeFolder(
        target,
        export,
        folder ? replace : null,
      )) {
        return;
      }
    } else {
      await ExportPlatform.write(target, export.files.first.text);
    }
    state.inform('Exported “$named” as Markdown.');
  } on Object catch (error) {
    state.report('Liquid did not export this Page: $error');
  }
}

class const ExportDialog({
  super.key,
  required final WorkspaceState state,
  required final String page,
  required final String title,
}) extends StatefulWidget {
  @override
  State<ExportDialog> createState() => _ExportDialogState();
}

class _ExportDialogState() extends State<ExportDialog> with Holds {
  var _include = false;
  bool get _showsSubpages => _pdf || widget.state.rowPages[widget.page] == null;
  bool get _subpages => _showsSubpages && _include;
  var _pdf = false;
  var _landscape = false;
  var _margin = PrintMargin.normal;
  late bool _letter = const {
    'US',
    'CA',
    'MX',
    'PH',
  }.contains(WidgetsBinding.instance.platformDispatcher.locale.countryCode);
  bool get _prints => Platform.isMacOS || Platform.isLinux;
  late final _leftOut = hold('left out Blocks', _read);

  @override
  void initState() {
    super.initState();
    if (_prints) _recall();
  }

  Future<void> _recall() async {
    final saved = await widget.state.workspace
        .remembered(key: 'page-export')
        .onError((_, _) => null);
    if (saved == null || !mounted || _changed) return;
    setState(() {
      _pdf = saved.startsWith('pdf/');
      _letter = saved.endsWith('/letter');
    });
  }

  bool _changed = false;

  Widget _choice<T>(
    String label,
    List<(T, String)> options,
    T selected,
    ValueChanged<T> change,
  ) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: WsMetrics.space4,
    children: [
      SizedBox(
        width: 90,
        child: Text(label, style: DangerDialog.text(context)),
      ),
      Segments<T>(
        options: options,
        selected: selected,
        onSelect: (value) => setState(() {
          _changed = true;
          change(value);
        }),
      ),
    ],
  );

  Future<List<BridgeLeftOut>> _read() async {
    try {
      final export = await widget.state.workspace.exportMarkdown(
        page: widget.page,
        subpages: _subpages,
      );
      return export.leftOut;
    } on Object catch (_) {
      return const [];
    }
  }

  void _export() {
    if (_prints) {
      widget.state.workspace
          .remember(
            key: 'page-export',
            value: "${_pdf ? 'pdf' : 'md'}/${_letter ? 'letter' : 'a4'}",
          )
          .ignore();
    }
    if (_pdf) {
      _print();
    } else {
      Navigator.of(context).pop(_subpages);
    }
  }

  String? _progress;
  bool _opening = false;

  Future<void> _print() async {
    if (ExportPlatform.printing) return;
    ExportPlatform.printing = true;
    final route = ModalRoute.of(context)!;
    final state = widget.state;
    void progress(String text) {
      if (!mounted || !route.isActive) throw const PrintCancelled();
      setState(() => _progress = text);
    }

    File? file;
    String? error;
    try {
      progress('Preparing the Page…');
      final print = PrintPage(
        state,
        NumberFormat.decimalPattern(numbersLocale(context)),
        daysLocale(context),
      )..progress = progress;
      final settings = PrintSettings(
        letter: _letter,
        landscape: _landscape,
        margin: _margin,
      );
      await WidgetsBinding.instance.endOfFrame;
      progress('Preparing the Page…');
      file = await PrintFiles.current!.writeParts(
        print.document(widget.page, settings, subpages: _subpages),
      );
      progress('Opening the browser…');
      _opening = true;
      if (!await ExportPlatform.openPrint(file)) {
        throw StateError('Browser unavailable');
      }
      file = null;
    } on PrintCancelled {
      return;
    } on TableChanged catch (change) {
      error = change.toString();
    } on FileSystemException catch (failure) {
      error = failure.osError?.errorCode == 28
          ? 'There is not enough disk space for the print copy.'
          : 'Liquid could not write the private print copy.';
    } on Object {
      error = _opening
          ? 'Liquid could not start the default browser. Check your browser settings and try again.'
          : 'Liquid could not read the Page for printing. Reopen it and try again.';
    } finally {
      if (file != null) {
        await PrintFiles.discard(file).catchError((Object _) {});
      }
      ExportPlatform.printing = false;
    }
    if (!mounted || !route.isActive) return;
    Navigator.of(context).pop();
    if (error != null) state.report(error);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final named = titled(widget.title);
    if (_progress case final message?) {
      return ActionDialog(
        title: 'Export “$named”',
        dismiss: 'Cancel',
        dismissible: !_opening,
        dismissReason: _opening ? 'The browser is opening.' : null,
        actions: const [],
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              BusySign(color: ws.textMuted),
              Expanded(child: Text(message, style: DangerDialog.text(context))),
            ],
          ),
        ],
      );
    }
    final leftOut = _leftOut.value;
    return ActionDialog(
      title: 'Export “$named”',
      actions: [
        PrimaryButton(label: 'Export…', shortcut: '⏎', onPressed: _export),
      ],
      children: [
        if (_prints)
          _choice('As', const [(false, 'Markdown'), (true, 'PDF')], _pdf, (
            value,
          ) {
            _pdf = value;
            if (!value) unawaited(_leftOut.read());
          }),
        if (_pdf) ...[
          _choice(
            'Paper',
            const [(false, 'A4'), (true, 'Letter')],
            _letter,
            (value) => _letter = value,
          ),
          _choice(
            'Orientation',
            const [(false, 'Portrait'), (true, 'Landscape')],
            _landscape,
            (value) => _landscape = value,
          ),
          _choice<PrintMargin>(
            'Margins',
            const [(.normal, 'Normal'), (.narrow, 'Narrow'), (.wide, 'Wide')],
            _margin,
            (value) => _margin = value,
          ),
        ] else
          Text(
            _subpages
                ? 'Exports “$named”, its subpages and the Pages of the rows it '
                      'shows, each as its own .md file in a folder.'
                : 'Exports “$named” as one .md file.',
            style: DangerDialog.text(context),
          ),
        if (_showsSubpages)
          Ticked(
            key: const Key('include subpages'),
            on: _subpages,
            onChanged: (on) {
              setState(() {
                _include = on;
                _leftOut.value = null;
              });
              if (!_pdf) unawaited(_leftOut.read());
            },
            label: _pdf
                ? 'Include subpages and the Pages of rows'
                : 'Include subpages and the Pages of rows, each as its own file '
                      'in a folder',
          ),
        if (_pdf) ...[
          Text(
            'The Page opens in your browser, where you can save it as a PDF.',
            style: DangerDialog.text(context),
          ),
          Text(
            'Comments and Conversation messages are left out. Toggles and folded groups print open.',
            style: DangerDialog.text(context),
          ),
        ] else if (leftOut != null && leftOut.isNotEmpty)
          Column(
            crossAxisAlignment: .start,
            spacing: WsMetrics.space2,
            children: [
              Text(
                'Without Markdown, left out:',
                style: DangerDialog.text(context),
              ),
              for (final left in leftOut)
                Row(
                  children: [
                    Icon(_icon(left.kind), size: 14, color: ws.textMuted),
                    const SizedBox(width: WsMetrics.space2),
                    Expanded(
                      child: Text(
                        left.name.isEmpty
                            ? _kind(left.kind)
                            : '${_kind(left.kind)} “${left.name}”',
                        overflow: .ellipsis,
                      ),
                    ),
                  ],
                ),
            ],
          ),
      ],
    );
  }
}
