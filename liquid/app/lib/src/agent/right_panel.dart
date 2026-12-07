import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// A tab of the right panel, in T3 Code's order: Diff first.
enum RightTab {
  diff('Diff'),
  terminal('Terminal');

  const RightTab(this.label);

  final String label;
}

/// The right panel beside the Chat, with its tabs above the open one, as T3 Code's.
class RightPanel extends StatelessWidget {
  const RightPanel({
    super.key,
    required this.tab,
    required this.onTab,
    required this.child,
  });

  final RightTab tab;
  final ValueChanged<RightTab> onTab;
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
          child: Row(
            children: [
              for (final value in RightTab.values)
                Semantics(
                  selected: value == tab,
                  inMutuallyExclusiveGroup: true,
                  child: InkWell(
                    key: Key('right panel tab ${value.label}'),
                    onTap: () => onTab(value),
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space4,
                      ),
                      alignment: Alignment.center,
                      decoration: BoxDecoration(
                        border: Border(
                          bottom: BorderSide(
                            color: value == tab
                                ? ws.accent
                                : Colors.transparent,
                            width: 2,
                          ),
                        ),
                      ),
                      child: Text(
                        value.label,
                        style: TextStyle(
                          color: value == tab ? ws.text : ws.textMuted,
                          fontWeight: WsMetrics.fwMedium,
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
        Expanded(child: child),
      ],
    );
  }
}
