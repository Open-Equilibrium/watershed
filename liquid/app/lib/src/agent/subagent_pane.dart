import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../listening.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'side_chat.dart';
import 'subagents_panel.dart';

class const SubagentPaneHeader({
  super.key,
  required final SideChat side,
  required final VoidCallback? onBack,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<SubagentPaneHeader> createState() => _SubagentPaneHeaderState();
}

class _SubagentPaneHeaderState()
    extends State<SubagentPaneHeader>
    with Listening {
  late final ThreadSession _parent;
  var _stopping = false;

  @override
  void initState() {
    super.initState();
    _parent = widget.side.main.thread;
    listen(_parent.lineage, () => setState(() {}));
  }

  Future<void> _stop(String id) async {
    setState(() => _stopping = true);
    await _parent.stopSubagent(id);
    if (mounted) setState(() => _stopping = false);
  }

  @override
  Widget build(BuildContext context) {
    final side = widget.side;
    final row = _parent.lineage.value?.subagents
        .where((row) => row.threadId == side.conversation.thread)
        .firstOrNull;
    return SubagentHeader(
      title: sideChatTitle(side.listed, subagent: true),
      onBack: widget.onBack,
      onOpenInMain: side.listed == null
          ? null
          : () => unawaited(side.openInMain()),
      onClose: widget.onClose,
      trailing: [
        if (row != null) SubagentStatus(row),
        if (row?.stop case final stop?)
          LiquidIconButton(
            icon: LucideIcons.square,
            tooltip: 'Stop subagent',
            onPressed: _stopping ? null : () => unawaited(_stop(stop)),
            disabledReason: 'Stopping…',
          ),
      ],
    );
  }
}

class const SubagentHeader({
  super.key,
  required final String title,
  required final VoidCallback? onBack,
  required final VoidCallback? onOpenInMain,
  required final VoidCallback onClose,
  final List<Widget> trailing = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.rowHeader,
      padding: const .symmetric(horizontal: WsMetrics.space1),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          if (onBack case final back?)
            LiquidIconButton(
              icon: LucideIcons.arrowLeft,
              tooltip: 'Back to subagents',
              onPressed: back,
            ),
          const SizedBox(width: WsMetrics.space1),
          Icon(LucideIcons.bot, size: WsMetrics.iconMd, color: ws.textFaint),
          const SizedBox(width: WsMetrics.space1),
          Expanded(
            child: Text(
              title,
              maxLines: 1,
              overflow: .ellipsis,
              style: compactStyle(ws.text),
            ),
          ),
          ...trailing,
          if (onOpenInMain case final open?)
            LiquidIconButton(
              icon: LucideIcons.arrowUpRight,
              tooltip: 'Open in main view',
              onPressed: open,
            ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: onClose,
          ),
        ],
      ),
    );
  }
}
