import 'package:flutter/services.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';

/// The plan an agent proposes in plan mode, as T3 Code's proposed-plan card.
class PlanCard extends StatelessWidget {
  const PlanCard({super.key, required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(LucideIcons.listTodo, size: 14, color: ws.textMuted),
              const SizedBox(width: WsMetrics.space3),
              Text(
                'Proposed plan',
                style: Theme.of(context).textTheme.labelMedium,
              ),
              const Spacer(),
              GhostButton(
                label: 'Copy',
                onPressed: () => Clipboard.setData(ClipboardData(text: text)),
              ),
            ],
          ),
          const SizedBox(height: WsMetrics.space2),
          MarkdownView(text: text, chat: true),
        ],
      ),
    );
  }
}
