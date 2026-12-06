import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class AgentCardFrame extends StatelessWidget {
  const AgentCardFrame({
    super.key,
    required this.title,
    required this.children,
    required this.actions,
  });

  final String title;
  final List<Widget> children;
  final List<Widget> actions;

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
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Text(title, style: Theme.of(context).textTheme.labelMedium),
          ...children,
          Row(
            spacing: WsMetrics.space2,
            children: [
              Icon(
                LucideIcons.shield,
                size: WsMetrics.iconSm,
                color: ws.warning,
              ),
              Text(
                'Waiting for approval',
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
              const Spacer(),
              ...actions,
            ],
          ),
        ],
      ),
    );
  }
}

class CardLine extends StatelessWidget {
  const CardLine(this.text, {super.key, this.action});

  final String text;
  final Widget? action;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Expanded(
        child: Text(
          text,
          style: TextStyle(
            color: context.ws.textMuted,
            fontSize: WsMetrics.fsCompact,
          ),
        ),
      ),
      ?action,
    ],
  );
}
