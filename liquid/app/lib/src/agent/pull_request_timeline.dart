import 'package:flutter/material.dart';

import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'git_list.dart';
import 'reactions.dart';

class const PullRequestTimeline({
  super.key,
  required final List<BridgeTimelineEvent> events,
  final Future<bool> Function(String subject, String content, bool reacted)?
  onReact,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (events.isEmpty) {
      return Center(
        child: Text(
          'No activity yet.',
          style: TextStyle(color: context.ws.textMuted),
        ),
      );
    }
    return ListView.builder(
      itemCount: events.length,
      itemBuilder: (context, index) =>
          _EventRow(event: events[index], onReact: onReact),
    );
  }
}

class const _EventRow({
  required final BridgeTimelineEvent event,
  required final Future<bool> Function(
    String subject,
    String content,
    bool reacted,
  )?
  onReact,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, verb) = switch (event.kind) {
      'commit' => (LucideIcons.gitCommit, 'committed'),
      'review' => (
        event.state == 'APPROVED'
            ? LucideIcons.checkCircle
            : LucideIcons.messagesSquare,
        _reviewVerb(event.state),
      ),
      _ => (LucideIcons.messagesSquare, 'commented'),
    };
    final when = activityTime(context, event.at);
    return Padding(
      padding: const .symmetric(vertical: WsMetrics.space2),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space2,
        children: [
          Padding(
            padding: const .only(top: 2),
            child: Icon(icon, size: 16, color: ws.textMuted),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: WsMetrics.space1,
              children: [
                Text(
                  '${event.author ?? 'Someone'} $verb · $when',
                  style: smallStyle(ws.textMuted),
                ),
                if (event.kind == 'commit')
                  Text(event.text, style: TextStyle(color: ws.text))
                else if (event.text.trim().isNotEmpty)
                  MarkdownView(text: event.text, chat: true),
                if (event.id case final id?)
                  ReactionBar(
                    key: ValueKey(id),
                    reactions: event.reactions ?? const [],
                    canReact: onReact != null,
                    onReact: (content, reacted) async =>
                        await onReact?.call(id, content, reacted) ?? false,
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  static String _reviewVerb(String? state) => switch (state) {
    'APPROVED' => 'approved',
    'CHANGES_REQUESTED' => 'requested changes',
    _ => 'reviewed',
  };
}
