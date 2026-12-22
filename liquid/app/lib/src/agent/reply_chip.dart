import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../listening.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'citation_text.dart';

class ReplyChip extends StatefulWidget {
  const ReplyChip({super.key, required this.state, this.focus, this.shown});

  final SessionState state;
  final FocusNode? focus;
  final bool Function()? shown;

  @override
  State<ReplyChip> createState() => _ReplyChipState();
}

class _ReplyChipState extends State<ReplyChip> with Listening {
  late var _reply = widget.state.composerDrafts.reply;
  late var _key = widget.state.composerDrafts.key;

  @override
  void initState() {
    super.initState();
    listen(widget.state.composerDrafts, _changed);
  }

  void _changed() {
    final drafts = widget.state.composerDrafts;
    final (reply, key) = (drafts.reply, drafts.key);
    if (identical(reply, _reply) && key == _key) return;
    if (reply != null && key == _key && (widget.shown?.call() ?? true)) {
      widget.focus?.requestFocus();
    }
    setState(() {
      _reply = reply;
      _key = key;
    });
  }

  @override
  Widget build(BuildContext context) {
    final reply = _reply;
    if (reply == null) return const SizedBox.shrink();
    final state = widget.state;
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.reply, size: 14, color: ws.textMuted),
          Text('Replying to', style: smallStyle(ws.textMuted)),
          Flexible(
            child: CitationChip(
              reply,
              onOpen: () => unawaited(
                state.openSource(
                  reply.threadId,
                  environment: reply.environmentId,
                ),
              ),
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Cancel reply',
            onPressed: () => state.composerDrafts.replyTo(null),
          ),
        ],
      ),
    );
  }
}
