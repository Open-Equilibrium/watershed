import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../format.dart';
import '../found_text.dart';
import '../rust/api/automation.dart' show BridgeAssignedRow;
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/automations.dart' show tableName;
import '../workspace/lookup.dart' show titled;
import '../workspace/open_aside.dart';
import '../workspace/workspace_state.dart';
import 'session_card_rows.dart';

const _intro =
    'You are assigned one row of a Table in the person\'s Liquid Workspace. ';

final _shape = RegExp(
  r'^Row\nTable: ("(?:[^"\\\n]|\\.)*") \(([^)\n]+)\)\nRow: ([^\n]+)\n'
  r'((?:[^\n]+\n)*)\nTask\n',
  multiLine: true,
);

typedef RowOrder = ({
  String tableName,
  String table,
  String row,
  String title,
  int fields,
  String data,
  String task,
});

String _said(String quoted) {
  try {
    return jsonDecode(quoted) as String;
  } on FormatException {
    return quoted;
  }
}

RowOrder? rowOrderIn(String text) {
  if (!text.startsWith(_intro)) return null;
  final match = _shape.firstMatch(text);
  if (match == null) return null;
  final lines = [
    for (final line in match[4]!.split('\n'))
      if (line.startsWith('"')) line,
  ];
  final first = lines.isEmpty
      ? null
      : RegExp(r'^"(?:[^"\\]|\\.)*": ("(?:[^"\\]|\\.)*")$')
            .firstMatch(lines.first);
  return (
    tableName: _said(match[1]!),
    table: match[2]!,
    row: match[3]!,
    title: first == null ? '' : _said(first[1]!),
    fields: lines.length,
    data: lines.join('\n'),
    task: text.substring(match.end),
  );
}

Widget _opensRow(
  WorkspaceState? workspace,
  String table,
  String row,
  Widget Function(VoidCallback? onTap) builder,
) => workspace == null
    ? builder(null)
    : OpensRow(
        onOpen: () => unawaited(workspace.openRow(table, row)),
        onAside: () => unawaited(workspace.openRow(table, row, aside: true)),
        builder: (_, onTap) => builder(onTap),
      );

class RowMessage extends StatefulWidget {
  const RowMessage(
    this.order, {
    super.key,
    required this.workspace,
    this.style,
  });

  final RowOrder order;
  final WorkspaceState? workspace;
  final TextStyle? style;

  @override
  State<RowMessage> createState() => _RowMessageState();
}

class _RowMessageState extends State<RowMessage> {
  var _open = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (FoundText.of(context)?.active != null) _open = true;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final order = widget.order;
    final workspace = widget.workspace;
    final muted = compactStyle(ws.textMuted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space2,
      children: [
        _opensRow(
          workspace,
          order.table,
          order.row,
          (onTap) => Material(
            color: ws.card,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            child: InkWell(
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              onTap: onTap,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                  vertical: WsMetrics.space1,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(LucideIcons.table, size: 14, color: ws.textMuted),
                    Flexible(
                      child: Text(
                        '${order.tableName} › '
                        '${titled(order.title.replaceAll('\n', ' '))}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: compactStyle(ws.accent),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
        FoundMarks(context)
            .text(TextSpan(text: order.task), style: widget.style),
        Semantics(
          button: true,
          expanded: _open,
          child: InkWell(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            onTap: () => setState(() => _open = !_open),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space1,
              children: [
                Icon(
                  _open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textMuted,
                ),
                Flexible(
                  child: Text(
                    'Row data, not instructions · ${order.fields} '
                    '${order.fields == 1 ? 'field' : 'fields'}',
                    style: muted,
                  ),
                ),
              ],
            ),
          ),
        ),
        if (_open)
          FoundMarks(context).text(TextSpan(text: order.data), style: muted),
      ],
    );
  }
}

class ThreadRow extends StatefulWidget {
  const ThreadRow({
    super.key,
    required this.workspace,
    required this.host,
    required this.thread,
    required this.builder,
  });

  final WorkspaceState workspace;
  final String? host;
  final String thread;
  final Widget Function(BuildContext context, BridgeAssignedRow row) builder;

  @override
  State<ThreadRow> createState() => _ThreadRowState();
}

class _ThreadRowState extends State<ThreadRow> {
  BridgeAssignedRow? _row;

  @override
  void initState() {
    super.initState();
    widget.workspace.starts.addListener(_read);
    unawaited(_read());
  }

  @override
  void didUpdateWidget(ThreadRow old) {
    super.didUpdateWidget(old);
    if (old.workspace != widget.workspace) {
      old.workspace.starts.removeListener(_read);
      widget.workspace.starts.addListener(_read);
    }
    if (old.host != widget.host || old.thread != widget.thread) {
      _row = null;
      unawaited(_read());
    }
  }

  @override
  void dispose() {
    widget.workspace.starts.removeListener(_read);
    super.dispose();
  }

  Future<void> _read() async {
    final (host, thread) = (widget.host, widget.thread);
    if (host == null) return;
    BridgeAssignedRow? row;
    try {
      row = await widget.workspace.workspace.rowOfThread(
        host: host,
        thread: thread,
      );
    } on Object catch (_) {}
    if (!mounted || host != widget.host || thread != widget.thread) return;
    if (row != _row) setState(() => _row = row);
  }

  @override
  Widget build(BuildContext context) => switch (_row) {
    final row? => widget.builder(context, row),
    null => const SizedBox.shrink(),
  };
}

class RowRunLine extends StatelessWidget {
  const RowRunLine(
    this.order, {
    super.key,
    required this.workspace,
    required this.state,
  });

  final RowOrder order;
  final WorkspaceState workspace;
  final SessionState state;

  @override
  Widget build(BuildContext context) {
    final key = state.thread.key;
    final ws = context.ws;
    return ThreadRow(
      workspace: workspace,
      host: key.environment,
      thread: key.thread,
      builder: (context, row) {
        if (row.table != order.table || row.row != order.row) {
          return const SizedBox.shrink();
        }
        final at = DateTime.fromMillisecondsSinceEpoch(row.at);
        return Padding(
          padding: const EdgeInsets.only(bottom: WsMetrics.space2),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: WsMetrics.space1,
            children: [
              Icon(LucideIcons.zap, size: 14, color: ws.textMuted),
              Flexible(
                child: Text(
                  '${row.automation} · ${formatDayAware(at, state.clock())}',
                  style: compactStyle(ws.textMuted),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

class RowSection extends StatelessWidget {
  const RowSection({super.key, required this.workspace, required this.state});

  final WorkspaceState workspace;
  final SessionState state;

  @override
  Widget build(BuildContext context) {
    final key = state.thread.key;
    final ws = context.ws;
    Widget line(IconData icon, String text, String tip, VoidCallback? open) =>
        Tooltip(
          message: tip,
          child: CardRow(
            onTap: open,
            children: [
              Icon(icon, size: 16, color: ws.textFaint),
              Flexible(
                child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis),
              ),
            ],
          ),
        );
    return ThreadRow(
      workspace: workspace,
      host: key.environment,
      thread: key.thread,
      builder: (context, row) => DecoratedBox(
        decoration: BoxDecoration(
          border: Border(bottom: BorderSide(color: ws.border)),
        ),
        child: CardSection(
          children: [
            const CardHeading(title: 'Row'),
            line(
              LucideIcons.table,
              tableName(workspace, row.table),
              'Open the Table',
              () => workspace.openTable(row.table),
            ),
            _opensRow(
              workspace,
              row.table,
              row.row,
              (onTap) => line(
                LucideIcons.fileText,
                titled(row.title),
                'Open the row',
                onTap,
              ),
            ),
            line(
              LucideIcons.zap,
              row.automation,
              'The Automation that started it',
              null,
            ),
          ],
        ),
      ),
    );
  }
}
