import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const AgentCardFrame({
  super.key,
  required final String title,
  required final List<Widget> children,
  required final List<Widget> actions,
  final Widget? status,
  final double spacing = WsMetrics.space2,
  final double iconSize = WsMetrics.iconSm,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space2,
        children: [
          Text(title, style: Theme.of(context).textTheme.labelMedium),
          ...children,
          SizedBox(
            width: .infinity,
            child: Wrap(
              alignment: .spaceBetween,
              crossAxisAlignment: .center,
              spacing: spacing,
              runSpacing: WsMetrics.space2,
              children: [
                status ??
                    Row(
                      mainAxisSize: .min,
                      spacing: spacing,
                      children: [
                        Icon(
                          LucideIcons.shield,
                          size: iconSize,
                          color: ws.warning,
                        ),
                        Text(
                          'Waiting for approval',
                          style: compactStyle(ws.warning),
                        ),
                      ],
                    ),
                FocusableButtons(
                  child: Wrap(
                    crossAxisAlignment: .center,
                    spacing: spacing,
                    runSpacing: WsMetrics.space2,
                    children: actions,
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class const CardLine(final String text, {super.key, final Widget? action})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    children: [
      Expanded(
        child: AddressedText(text, style: compactStyle(context.ws.textMuted)),
      ),
      if (action case final action?) FocusableButtons(child: action),
    ],
  );
}

class const TaskLine(
  final String text, {
  super.key,
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    padding: const .symmetric(
      horizontal: WsMetrics.space4,
      vertical: WsMetrics.space2,
    ),
    decoration: roundedBox(context.ws.subtle),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        SmallIcon(LucideIcons.calendarClock, context.ws.textFaint),
        Expanded(child: Text(text, style: compactStyle(context.ws.text))),
        ...actions,
      ],
    ),
  );
}
