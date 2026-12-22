import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/markdown.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'workspace_state.dart';

abstract final class ExportPlatform {
  static Future<String?> Function(String name) saveLocation = (name) async =>
      (await getSaveLocation(suggestedName: name))?.path;

  static Future<void> Function(String path, String text) write =
      (path, text) async {
        final file = File(path);
        await file.parent.create(recursive: true);
        await file.writeAsString(text);
      };
}

IconData _icon(BridgeBlockKind kind) => switch (kind) {
  BridgeBlockKind.media => LucideIcons.image,
  BridgeBlockKind.whiteboard => LucideIcons.presentation,
  BridgeBlockKind.chart => LucideIcons.barChart3,
  BridgeBlockKind.calculation => LucideIcons.calculator,
  BridgeBlockKind.conversation => LucideIcons.messagesSquare,
  _ => LucideIcons.puzzle,
};

String _kind(BridgeBlockKind kind) => switch (kind) {
  BridgeBlockKind.media => 'Media',
  BridgeBlockKind.whiteboard => 'Whiteboard',
  BridgeBlockKind.chart => 'Chart',
  BridgeBlockKind.calculation => 'Calculation',
  BridgeBlockKind.conversation => 'Conversation',
  _ => 'Block',
};

Future<void> exportMarkdown(
  BuildContext context,
  WorkspaceState state,
  String page,
) async {
  final title = state.titleOf(page);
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
    final target = await ExportPlatform.saveLocation(
      subpages ? named : '$named.md',
    );
    if (target == null) return;
    if (subpages) {
      for (final file in export.files) {
        await ExportPlatform.write('$target/${file.path}', file.text);
      }
    } else {
      await ExportPlatform.write(target, export.files.first.text);
    }
    state.inform('Exported “$named” as Markdown.');
  } on Object catch (error) {
    state.report('Liquid did not export this Page: $error');
  }
}

class ExportDialog extends StatefulWidget {
  const ExportDialog({
    super.key,
    required this.state,
    required this.page,
    required this.title,
  });

  final WorkspaceState state;
  final String page;
  final String title;

  @override
  State<ExportDialog> createState() => _ExportDialogState();
}

class _ExportDialogState extends State<ExportDialog> {
  var _subpages = false;
  List<BridgeLeftOut>? _leftOut;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    final subpages = _subpages;
    try {
      final export = await widget.state.workspace.exportMarkdown(
        page: widget.page,
        subpages: subpages,
      );
      if (mounted && subpages == _subpages) {
        setState(() => _leftOut = export.leftOut);
      }
    } on Object catch (_) {
      if (mounted) setState(() => _leftOut = const []);
    }
  }

  void _export() => Navigator.of(context).pop(_subpages);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final named = titled(widget.title);
    final leftOut = _leftOut;
    return ActionDialog(
      title: 'Export as Markdown',
      actions: [
        PrimaryButton(label: 'Export…', shortcut: '⏎', onPressed: _export),
      ],
      children: [
        Text(
          _subpages
              ? 'Exports “$named”, its subpages and the Pages of the rows it '
                    'shows, each as its own .md file in a folder.'
              : 'Exports “$named” as one .md file.',
          style: DangerDialog.text(context),
        ),
        if (widget.state.rowPages[widget.page] == null)
          Row(
            children: [
              Checkbox(
                key: const Key('include subpages'),
                value: _subpages,
                onChanged: (on) {
                  setState(() {
                    _subpages = on ?? false;
                    _leftOut = null;
                  });
                  _read();
                },
              ),
              const Expanded(
                child: Text(
                  'Include subpages and the Pages of rows, each as its own file '
                  'in a folder',
                ),
              ),
            ],
          ),
        if (leftOut != null && leftOut.isNotEmpty)
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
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
                        overflow: TextOverflow.ellipsis,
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
