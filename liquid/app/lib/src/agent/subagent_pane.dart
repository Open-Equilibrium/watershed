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

class SubagentPaneHeader extends StatefulWidget {
  const SubagentPaneHeader({
    super.key,
    required this.side,
    required this.onBack,
    required this.onClose,
  });

  final SideChat side;
  final VoidCallback? onBack;
  final VoidCallback onClose;

  @override
  State<SubagentPaneHeader> createState() => _SubagentPaneHeaderState();
}

class _SubagentPaneHeaderState extends State<SubagentPaneHeader>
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
    final ws = context.ws;
    final side = widget.side;
    final row = _parent.lineage.value?.subagents
        .where((row) => row.threadId == side.conversation.thread)
        .firstOrNull;
    return Container(
      height: WsMetrics.rowHeader,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          if (widget.onBack case final back?)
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
              sideChatTitle(side.listed, subagent: true),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: compactStyle(ws.text),
            ),
          ),
          if (row != null) SubagentStatus(row),
          if (row?.stop case final stop?)
            LiquidIconButton(
              icon: LucideIcons.square,
              tooltip: 'Stop subagent',
              onPressed: _stopping ? null : () => unawaited(_stop(stop)),
              disabledReason: 'Stopping…',
            ),
          if (side.listed != null)
            LiquidIconButton(
              icon: LucideIcons.arrowUpRight,
              tooltip: 'Open in main view',
              onPressed: () => unawaited(side.openInMain()),
            ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }
}
