import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'git_list.dart';
import 'reactions.dart';

class const RemoteComment({
  super.key,
  required final String id,
  required final String? author,
  required final String at,
  required final String body,
  final bool internal = false,
  required final List<BridgeReaction> reactions,
  final VoidCallback? onEdit,
  required final Future<bool> Function(String content, bool reacted)? onReact,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            Flexible(
              child: Text(
                '${author ?? 'Someone'} · ${activityTime(at)}',
                style: smallStyle(ws.textMuted, WsMetrics.fwMedium),
              ),
            ),
            if (internal) Text('Internal note', style: smallStyle(ws.warning)),
          ],
        ),
        Row(
          crossAxisAlignment: .start,
          children: [
            Expanded(child: MarkdownView(text: body, chat: true)),
            if (onEdit case final edit?)
              LiquidIconButton(
                icon: LucideIcons.pencil,
                tooltip: 'Edit comment',
                onPressed: edit,
              ),
          ],
        ),
        ReactionBar(
          key: ValueKey(id),
          reactions: reactions,
          canReact: onReact != null,
          onReact: onReact ?? (_, _) async => false,
        ),
      ],
    );
  }
}
