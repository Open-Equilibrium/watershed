import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'page_block.dart';
import 'workspace_state.dart';

class ConversationHeading extends StatelessWidget {
  const ConversationHeading({
    super.key,
    required this.title,
    this.detail,
    this.action,
  });

  final String title;
  final String? detail;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.rowHeader,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space4,
        end: WsMetrics.space2,
      ),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(
            LucideIcons.messagesSquare,
            size: WsMetrics.iconSm,
            color: ws.textMuted,
          ),
          Expanded(
            child: Text.rich(
              TextSpan(
                text: title,
                style: compactStyle(ws.text),
                children: [
                  if (detail case final detail?)
                    TextSpan(
                      text: '  $detail',
                      style: smallStyle(ws.textMuted),
                    ),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          ?action,
        ],
      ),
    );
  }
}

class ConversationReference extends PageBlock {
  const ConversationReference({
    super.key,
    required super.views,
    required super.view,
  });

  @override
  State<ConversationReference> createState() => _ConversationReferenceState();
}

class _ConversationReferenceState extends State<ConversationReference> {
  late final BlockWatch _watch;
  var _title = '';

  @override
  void initState() {
    super.initState();
    _watch = BlockWatch(
      widget.views,
      widget.view.block,
      _read,
      widget.views.state.readFailed,
    );
  }

  @override
  void dispose() {
    _watch.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    final state = widget.views.state;
    try {
      final answer = await state.read(
        query(
          BridgeQueryKind.conversation,
          page: widget.views.page,
          block: widget.view.block,
        ),
      );
      if (!mounted) return;
      setState(() => _title = answer.conversation?.thread?.title ?? '');
    } on Object catch (error) {
      if (mounted) state.readFailed(error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      decoration: roundedBox(ws.card, border: ws.border),
      child: ConversationHeading(
        title: _title.isEmpty ? 'Conversation' : _title,
        detail: 'Messages stay on the agent host',
      ),
    );
  }
}
