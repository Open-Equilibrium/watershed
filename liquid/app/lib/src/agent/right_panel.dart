import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// The right panel beside the Chat, with its tabs above the open one, as T3 Code's.
/// Diff is its first tab; further tabs join it as their surfaces are built.
class RightPanel extends StatelessWidget {
  const RightPanel({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: ws.border)),
          ),
          child: Semantics(
            selected: true,
            inMutuallyExclusiveGroup: true,
            child: Container(
              key: const Key('right panel tab Diff'),
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
              alignment: Alignment.center,
              decoration: BoxDecoration(
                border: Border(bottom: BorderSide(color: ws.accent, width: 2)),
              ),
              child: Text(
                'Diff',
                style: TextStyle(
                  color: ws.text,
                  fontWeight: WsMetrics.fwMedium,
                ),
              ),
            ),
          ),
        ),
        Expanded(child: child),
      ],
    );
  }
}
