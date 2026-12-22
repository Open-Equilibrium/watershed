import 'package:flutter/material.dart';

import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'git_list.dart';
import 'reactions.dart';

class PullRequestTimeline extends StatelessWidget {
  const PullRequestTimeline({super.key, required this.events, this.onReact});

  final List<BridgeTimelineEvent> events;
  final Future<bool> Function(String subject, String content, bool reacted)?
  onReact;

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

class _EventRow extends StatelessWidget {
  const _EventRow({required this.event, required this.onReact});

  final BridgeTimelineEvent event;
  final Future<bool> Function(String subject, String content, bool reacted)?
  onReact;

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
    final when = activityTime(event.at);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Icon(icon, size: 16, color: ws.textMuted),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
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
