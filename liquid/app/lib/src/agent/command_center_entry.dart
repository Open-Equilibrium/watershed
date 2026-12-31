import 'package:flutter/material.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const CommandCenterEntry({
  super.key,
  required final VoidCallback onPressed,
  final bool compact = false,
}) extends StatelessWidget {
  static const label = 'Search, run or ask';

  static double widthOf({required bool compact}) =>
      compact ? WsMetrics.sizeButton : WsMetrics.widthCommandEntry;

  @override
  Widget build(BuildContext context) {
    if (compact) {
      return LiquidIconButton(
        key: const Key('command center entry'),
        icon: LucideIcons.search,
        tooltip: label,
        onPressed: onPressed,
      );
    }
    final ws = context.ws;
    final shortcut = Keymap.of(context).label(.commandCenter);
    final text = compactStyle(ws.textMuted);
    return ChromeButton(
      key: const Key('command center entry'),
      label: label,
      cursor: SystemMouseCursors.text,
      onPressed: onPressed,
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: Container(
          width: widthOf(compact: false),
          height: WsMetrics.heightCommandEntry,
          padding: const EdgeInsetsDirectional.only(start: 10, end: 9),
          decoration: roundedBox(hovered ? ws.hover : ws.field),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: OneLine(
                  label,
                  text.copyWith(
                    height: WsMetrics.lhCompact / WsMetrics.fsCompact,
                  ),
                ),
              ),
              Text(
                shortcut,
                style: text.copyWith(
                  fontSize: WsMetrics.fsSmall,
                  fontFeatures: const [.tabularFigures()],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
