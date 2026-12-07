import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';

class PullRequestTimeline extends StatelessWidget {
  const PullRequestTimeline({super.key, required this.events});

  final List<BridgeTimelineEvent> events;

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
      itemBuilder: (context, index) => _EventRow(event: events[index]),
    );
  }
}

class _EventRow extends StatelessWidget {
  const _EventRow({required this.event});

  final BridgeTimelineEvent event;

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
    final time = DateTime.tryParse(event.at)?.toLocal();
    final when = time == null
        ? event.at
        : DateFormat('MMM d, HH:mm').format(time);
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
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.textMuted,
                  ),
                ),
                if (event.kind == 'commit')
                  Text(event.text, style: TextStyle(color: ws.text))
                else if (event.text.trim().isNotEmpty)
                  MarkdownView(text: event.text, chat: true),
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
