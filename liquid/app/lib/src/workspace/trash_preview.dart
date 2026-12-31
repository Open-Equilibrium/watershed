import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/history.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'page_view.dart';
import 'workspace_state.dart';

class const TrashPreview({
  super.key,
  required final WorkspaceState state,
  required final BridgeTrashed entry,
  required final BridgeTrashItem item,
  required final List<HostAgent> agents,
  final Widget? below,
}) extends StatefulWidget {
  @override
  State<TrashPreview> createState() => _TrashPreviewState();
}

class _TrashPreviewState() extends State<TrashPreview> {
  WorkspaceState? _preview;
  String? _error;
  final _rows = <List<String>>[];
  bool _more = false;
  bool _loading = false;
  String? _path;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void dispose() {
    if (_preview case final preview?) unawaited(_release(preview));
    super.dispose();
  }

  Future<void> _release(WorkspaceState preview) async {
    await preview.dispose();
    preview.workspace.dispose();
  }

  Future<void> _read() async {
    if (_loading || widget.item.unreadable) return;
    _loading = true;
    final item = widget.item;
    final workspace = widget.state.workspace;
    try {
      switch (item.kind) {
        case .page || .template:
          final version = await workspace.preview(
            page: item.id,
            to: widget.entry.action,
            of: const [],
          );
          if (version == null) {
            throw StateError('This version is no longer available.');
          }
          final next = WorkspaceState(
            version.workspace,
            weekBegins: widget.state.weekBegins,
          );
          try {
            await next.start(show: false);
          } on Object {
            await _release(next);
            rethrow;
          }
          if (!mounted) {
            await _release(next);
            return;
          }
          _preview = next;
        case .table:
          final rows = await workspace.trashTable(
            table: item.id,
            start: _rows.isEmpty ? 0 : _rows.length - 1,
          );
          _more = rows.length == 101;
          _rows.addAll(rows.skip(_rows.isEmpty ? 0 : 1));
        case .source:
          _path = await workspace.sourcePath(sourceId: item.id);
        case .app:
          break;
      }
    } on Object catch (error) {
      _error = '$error';
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    if (_preview case final preview?) {
      return WorkspacePage(
        state: preview,
        open: OpenPage(widget.entry.area, item.id),
        version: true,
        deleted: (title: item.name, icon: item.icon),
        agents: widget.agents,
        below: widget.below,
      );
    }
    return ListView(
      padding: .zero,
      children: [_summary(context), ?widget.below],
    );
  }

  Widget _summary(BuildContext context) {
    final item = widget.item;
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space3,
      children: [
        Text(
          titled(item.name),
          style: Theme.of(context).textTheme.headlineSmall,
        ),
        if (item.unreadable)
          Text('Unreadable', style: smallStyle(ws.danger))
        else if (_error case final error?)
          Text(error, style: smallStyle(ws.danger))
        else if (_loading)
          const LoadingRow()
        else if (item.kind == .source) ...[
          if (_path case final path?) SelectableText(path),
          const Text(
            'Restoring brings back the Source and its View tabs. The original stays where it is.',
          ),
        ] else if (item.kind == .app)
          const Text('Restoring brings back the App and its own Tables.')
        else if (_rows.isNotEmpty) ...[
          SingleChildScrollView(
            scrollDirection: .horizontal,
            child: Table(
              defaultColumnWidth: const FixedColumnWidth(152),
              children: [
                for (final (i, row) in _rows.indexed)
                  TableRow(
                    decoration: ruledBox(ws),
                    children: [
                      for (final value in row)
                        Padding(
                          padding: const .all(WsMetrics.space2),
                          child: SelectableText(
                            value,
                            style: i == 0
                                ? smallStyle(ws.textMuted)
                                : uiStyle(ws.text),
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
          if (_more)
            GhostButton(
              label: 'Show more',
              onPressed: () => unawaited(_read()),
            ),
        ],
      ],
    );
  }
}
