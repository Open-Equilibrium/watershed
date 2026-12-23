import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chat_settings.dart';
import 'session_card_rows.dart';
import 'side_thread_trigger.dart';

bool showsLineage(BridgeLineage lineage) =>
    lineage.running > 0 ||
    lineage.canDisconnect ||
    lineage.rows.any((row) => row.group != .sideChats);

bool showsSideChats(BridgeLineage lineage) =>
    lineage.rows.any((row) => row.group == .sideChats);

class const LineageSection({
  super.key,
  required final SessionState state,
  required final BridgeLineage lineage,
  required final bool divided,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    List<BridgeLineageRow> rowsIn(BridgeLineageGroup group) => [
      for (final row in lineage.rows)
        if (row.group == group) row,
    ];
    final related = rowsIn(.related);
    final active = rowsIn(.active);
    final previous = rowsIn(.previous);
    final headed =
        lineage.running > 0 ||
        lineage.canDisconnect ||
        related.isNotEmpty ||
        active.isNotEmpty;
    return CardSection(
      divided: divided,
      children: [
        if (headed)
          CardHeading(
            title: lineage.running > 0
                ? 'Lineage · ${lineage.running} running'
                : 'Lineage',
            trailing: lineage.canDisconnect ? _MoreMenu(state: state) : null,
          ),
        if (related.isNotEmpty) _rows(state, lineage, related),
        if (active.isNotEmpty) _rows(state, lineage, active),
        if (previous.isNotEmpty)
          _PreviousAgents(state: state, lineage: lineage, rows: previous),
      ],
    );
  }
}

class const SideChatsSection({
  super.key,
  required final SessionState state,
  required final BridgeLineage lineage,
  required final bool divided,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final chats = [
      for (final row in lineage.rows)
        if (row.group == .sideChats) row,
    ];
    final running = lineage.sideChatsRunning;
    return CardSection(
      divided: divided,
      children: [
        CardHeading(
          title: running > 0 ? 'Side chats · $running running' : 'Side chats',
        ),
        _rows(state, lineage, chats),
      ],
    );
  }
}

PagedRows _rows(
  SessionState state,
  BridgeLineage lineage,
  List<BridgeLineageRow> rows,
) => PagedRows(
  initial: 6,
  page: 12,
  rows: [
    for (final row in rows)
      _LineageRow(state: state, lineage: lineage, row: row),
  ],
);

class const _PreviousAgents({
  required final SessionState state,
  required final BridgeLineage lineage,
  required final List<BridgeLineageRow> rows,
}) extends StatefulWidget {
  @override
  State<_PreviousAgents> createState() => _PreviousAgentsState();
}

class _PreviousAgentsState() extends State<_PreviousAgents> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final small = TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwRegular,
    );
    final failed = widget.rows.where((row) => row.failed).length;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        CardRow(
          onTap: () => setState(() => _open = !_open),
          children: [
            Icon(LucideIcons.bot, size: 16, color: ws.textFaint),
            const Flexible(
              child: Text('Previous agents', maxLines: 1, overflow: .ellipsis),
            ),
            if (failed > 0)
              Text('$failed failed', style: small.copyWith(color: ws.danger)),
            if (!_open)
              Text(
                '${widget.rows.length}',
                style: small.copyWith(color: ws.textFaint),
              ),
            Transform.rotate(
              angle: _open ? 0 : -math.pi / 2,
              child: Icon(
                LucideIcons.chevronDown,
                size: 16,
                color: ws.textFaint,
              ),
            ),
          ],
        ),
        if (_open) _rows(widget.state, widget.lineage, widget.rows),
      ],
    );
  }
}

class const _LineageRow({
  required final SessionState state,
  required final BridgeLineage lineage,
  required final BridgeLineageRow row,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final relation = _relationLabel(row.relation);
    final small = TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwRegular,
    );
    final stop = row.stopSubagent;
    final beside = row.relation == .subagent || row.relation == .sideChat;
    void open([SideThreadIntent? intent]) =>
        unawaited(thread.openRelated(row.threadId, intent: intent));
    return Tooltip(
      message:
          '${row.title}\nOpen ${relation.toLowerCase()}'
          '${beside ? '' : ' in this chat'}',
      child: SideThreadTrigger(
        onOpen: beside ? open : null,
        builder: (context, openBeside) => CardRow(
          onTap: openBeside ?? open,
          children: [
            Icon(_relationIcon(row.relation), size: 16, color: ws.textFaint),
            Flexible(child: Text(row.title, maxLines: 1, overflow: .ellipsis)),
            Text(
              _outcome(row),
              style: row.failed
                  ? small.copyWith(color: ws.danger)
                  : small.copyWith(color: ws.textMuted),
            ),
            if (row.mergeTarget)
              LiquidIconButton(
                icon: LucideIcons.gitMerge,
                tooltip: _mergeTip(lineage),
                semanticsLabel: _mergeLabel(lineage),
                onPressed: lineage.canMerge
                    ? () => unawaited(thread.mergeBack())
                    : null,
                disabledReason: _mergeTip(lineage),
              ),
            if (stop != null)
              LiquidIconButton(
                icon: LucideIcons.square,
                tooltip: 'Stop subagent',
                semanticsLabel: 'Stop subagent ${row.title}',
                onPressed: () => unawaited(thread.stopSubagent(stop)),
              ),
          ],
        ),
      ),
    );
  }

  static String _outcome(BridgeLineageRow row) {
    final started = row.startedMs;
    if (row.failed || started == null || row.relation != .subagent) {
      return row.statusLabel;
    }
    final ended = row.endedMs ?? DateTime.now().millisecondsSinceEpoch;
    return formatDuration(ended - started);
  }

  static String _mergeLabel(BridgeLineage lineage) {
    final target = lineage.mergeTargetTitle;
    return target == null
        ? 'Merge back to source conversation'
        : 'Merge back to $target';
  }

  static String _mergeTip(BridgeLineage lineage) {
    if (!lineage.mergeReady) {
      return 'Complete a run in this fork before merging it back';
    }
    final target = lineage.mergeTargetTitle;
    return target == null
        ? 'Merge this conversation back into its source'
        : 'Merge this conversation back into $target';
  }

  static String _relationLabel(BridgeLineageRelation relation) =>
      switch (relation) {
        .contextTransfer => 'Context transfer',
        .subagent => 'Subagent',
        .parentAgent => 'Parent agent',
        .fork => 'Fork',
        .parentThread => 'Parent thread',
        .sideChat => 'Side chat',
      };

  static IconData _relationIcon(BridgeLineageRelation relation) =>
      switch (relation) {
        .parentAgent || .parentThread => LucideIcons.cornerLeftUp,
        .subagent => LucideIcons.bot,
        .sideChat => LucideIcons.messagesSquare,
        .contextTransfer || .fork => LucideIcons.gitFork,
      };
}

class const _MoreMenu({required final SessionState state})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final thread = state.thread;
    return MenuButton<bool>(
      tooltip: 'More actions',
      icon: LucideIcons.ellipsis,
      onSelected: (_) => unawaited(thread.disconnect()),
      entries: (choose) => [
        MenuRow(
          icon: LucideIcons.unplug,
          label: 'Disconnect agent thread',
          onTap: () => choose(true),
        ),
      ],
    );
  }
}
