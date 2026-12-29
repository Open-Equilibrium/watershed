import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../format.dart';
import '../found_text.dart';
import '../menu.dart' show touchTarget;
import '../rust/api/automation.dart' show BridgeAssignedRow;
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/automations.dart' show tableName;
import '../workspace/lookup.dart' show titled;
import '../workspace/open_aside.dart';
import '../workspace/table_view_parts.dart' show touchFirst;
import '../workspace/workspace_state.dart';
import 'folded_text.dart';
import 'session_card_rows.dart';

final _intro = RegExp(
  r"^You are assigned (?:one row|\d+ rows) of a Table in the person's Liquid "
  'Workspace\\. ',
);

final _head = RegExp(
  r'^Rows?\nTable: ("(?:[^"\\\n]|\\.)*") \(([^)\n]+)\)\n',
  multiLine: true,
);

final _title = RegExp(r'^"(?:[^"\\]|\\.)*": ("(?:[^"\\]|\\.)*")$');

typedef OrderedRow = ({
  String row,
  String title,
  int fields,
  String data,
  bool page,
});

typedef RowOrder = ({
  String tableName,
  String table,
  List<OrderedRow> rows,
  String task,
});

String _said(String quoted) {
  try {
    return jsonDecode(quoted) as String;
  } on FormatException {
    return quoted;
  }
}

OrderedRow _rowIn(String part) {
  final [first, ...lines] = part.split('\n');
  final fields = [
    for (final line in lines)
      if (line.startsWith('"')) line,
  ];
  final title = fields.isEmpty ? null : _title.firstMatch(fields.first);
  return (
    row: first.substring(_rowKey.length),
    title: title == null ? '' : _said(title[1]!),
    fields: fields.length,
    data: fields.join('\n'),
    page: lines.any((line) => line.startsWith('Page: ')),
  );
}

const _rowKey = 'Row: ';
const _workspaceKey = 'Workspace\n';
const _taskKey = 'Task\n';

RowOrder? rowOrderIn(String text) {
  if (!_intro.hasMatch(text)) return null;
  final head = _head.firstMatch(text);
  if (head == null) return null;
  var at = head.end;
  if (text.startsWith('\n', at)) at++;
  final rows = <OrderedRow>[];
  while (text.startsWith(_rowKey, at) || text.startsWith(_workspaceKey, at)) {
    final end = text.indexOf('\n\n', at);
    if (end < 0) return null;
    if (text.startsWith(_rowKey, at)) rows.add(_rowIn(text.substring(at, end)));
    at = end + 2;
  }
  if (rows.isEmpty || !text.startsWith(_taskKey, at)) return null;
  return (
    tableName: _said(head[1]!),
    table: head[2]!,
    rows: rows,
    task: text.substring(at + _taskKey.length),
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

class const RowMessage(
  final RowOrder order, {
  super.key,
  required final WorkspaceState? workspace,
  final TextStyle? style,
}) extends StatefulWidget {
  @override
  State<RowMessage> createState() => _RowMessageState();
}

class _RowMessageState() extends State<RowMessage> {
  var _open = false;
  var _listed = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (FoundText.of(context)?.active != null) _open = true;
  }

  void _unfold(VoidCallback change, bool open) {
    setState(change);
    if (!open) const Unfolded().dispatch(context);
  }

  Widget _chip(String text, VoidCallback? onTap, {bool? listed}) {
    final ws = context.ws;
    return Semantics(
      expanded: listed,
      child: Material(
        color: ws.card,
        borderRadius: .circular(WsMetrics.radius),
        child: InkWell(
          borderRadius: .circular(WsMetrics.radius),
          onTap: onTap,
          child: _Target(
            padding: WsMetrics.space3,
            children: [
              Icon(LucideIcons.table, size: 14, color: ws.textMuted),
              Flexible(
                child: Text(
                  text,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: compactStyle(ws.accent),
                ),
              ),
              if (listed != null)
                Icon(
                  listed ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textMuted,
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _several(RowOrder order) => Column(
    crossAxisAlignment: .start,
    children: [
      _chip(
        '${order.tableName} › ${order.rows.length} rows',
        () => _unfold(() => _listed = !_listed, _listed),
        listed: _listed,
      ),
      if (_listed)
        for (final row in order.rows)
          _opensRow(
            widget.workspace,
            order.table,
            row.row,
            (onTap) => InkWell(
              borderRadius: .circular(WsMetrics.radius),
              onTap: onTap,
              child: _Target(
                padding: WsMetrics.space3,
                children: [
                  Icon(
                    row.page ? LucideIcons.fileText : LucideIcons.table,
                    size: 14,
                    color: context.ws.textFaint,
                  ),
                  Flexible(
                    child: Text(
                      titled(row.title.replaceAll('\n', ' ')),
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(context.ws.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final order = widget.order;
    final muted = compactStyle(ws.textMuted);
    final first = order.rows.first;
    final one = order.rows.length == 1;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        if (one)
          _opensRow(
            widget.workspace,
            order.table,
            first.row,
            (onTap) => _chip(
              '${order.tableName} › '
              '${titled(first.title.replaceAll('\n', ' '))}',
              onTap,
            ),
          )
        else
          _several(order),
        FoundMarks(context)
            .text(TextSpan(text: order.task), style: widget.style),
        Semantics(
          button: true,
          expanded: _open,
          child: InkWell(
            borderRadius: .circular(WsMetrics.radius),
            onTap: () => _unfold(() => _open = !_open, _open),
            child: _Target(
              spacing: WsMetrics.space1,
              children: [
                Icon(
                  _open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textMuted,
                ),
                Flexible(
                  child: Text(
                    'Row data, not instructions · '
                    '${one ? plural(first.fields, 'field') : plural(order.rows.length, 'row')}',
                    style: muted,
                  ),
                ),
              ],
            ),
          ),
        ),
        if (_open)
          FoundMarks(context).text(
            TextSpan(text: order.rows.map((row) => row.data).join('\n\n')),
            style: muted,
          ),
      ],
    );
  }
}

class const _Target({
  required final List<Widget> children,
  final double padding = 0,
  final double spacing = WsMetrics.space2,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(minHeight: touchFirst ? touchTarget : 0),
    child: Padding(
      padding: .symmetric(
        horizontal: padding,
        vertical: padding == 0 ? 0 : WsMetrics.space1,
      ),
      child: Row(mainAxisSize: .min, spacing: spacing, children: children),
    ),
  );
}

class const ThreadRow({
  super.key,
  required final WorkspaceState workspace,
  required final String? host,
  required final String thread,
  required final Widget Function(BuildContext context, BridgeAssignedRow row)
  builder,
}) extends StatefulWidget {
  @override
  State<ThreadRow> createState() => _ThreadRowState();
}

class _ThreadRowState() extends State<ThreadRow> {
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

Iterable<(String, String)> _places(BridgeAssignedRow row) => [
  (row.table, row.row),
  for (final other in row.others) (other.table, other.row),
];

class const RowRunLine(
  final RowOrder order, {
  super.key,
  required final WorkspaceState workspace,
  required final SessionState state,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final key = state.thread.key;
    final ws = context.ws;
    return ThreadRow(
      workspace: workspace,
      host: key.environment,
      thread: key.thread,
      builder: (context, row) {
        final named = {for (final row in order.rows) (order.table, row.row)};
        if (!_places(row).any(named.contains)) {
          return const SizedBox.shrink();
        }
        final at = DateTime.fromMillisecondsSinceEpoch(row.at * 1000);
        return Padding(
          padding: const .only(bottom: WsMetrics.space2),
          child: Row(
            mainAxisSize: .min,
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

class const RowSection({
  super.key,
  required final WorkspaceState workspace,
  required final SessionState state,
}) extends StatelessWidget {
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
              Flexible(child: Text(text, maxLines: 1, overflow: .ellipsis)),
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
            CardHeading(title: row.others.isEmpty ? 'Row' : 'Rows'),
            line(
              LucideIcons.table,
              tableName(workspace, row.table),
              'Open the Table',
              () => workspace.openTable(row.table),
            ),
            for (final (table, id, title) in [
              (row.table, row.row, row.title),
              for (final other in row.others)
                (other.table, other.row, other.title),
            ])
              _opensRow(
                workspace,
                table,
                id,
                (onTap) => line(
                  LucideIcons.fileText,
                  titled(title),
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
