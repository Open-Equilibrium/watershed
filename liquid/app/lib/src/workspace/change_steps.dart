import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const ChangeSteps({
  super.key,
  required final int at,
  required final int count,
  final String? what,
  final Color? color,
  required final ValueChanged<int>? onStep,
}) extends StatelessWidget {
  static Widget rule(BuildContext context) => SizedBox(
    height: WsMetrics.space5,
    child: VerticalDivider(width: WsMetrics.space3, color: context.ws.border),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget step(IconData icon, String which, int by) => LiquidIconButton(
      key: Key('review $which'),
      icon: icon,
      tooltip: '${capitalized(which)} change',
      onPressed: count > 1 ? () => onStep!(by) : null,
      disabledReason: 'This is the only change',
    );
    final place = Padding(
      padding: const .symmetric(horizontal: WsMetrics.space2),
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: '$at',
              style: TextStyle(
                color: color ?? ws.text,
                fontWeight: WsMetrics.fwBold,
              ),
            ),
            TextSpan(text: ' of $count'),
          ],
        ),
        style: const TextStyle(fontFeatures: [.tabularFigures()]),
      ),
    );
    return Row(
      mainAxisSize: .min,
      spacing: 2,
      children: [
        switch (what) {
          final what? => Tooltip(message: what, child: place),
          null => place,
        },
        if (onStep != null) ...[
          rule(context),
          step(LucideIcons.arrowUp, 'previous', -1),
          step(LucideIcons.arrowDown, 'next', 1),
        ],
      ],
    );
  }
}
