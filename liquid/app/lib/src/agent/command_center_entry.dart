import 'package:flutter/material.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class CommandCenterEntry extends StatelessWidget {
  const CommandCenterEntry({super.key, required this.onPressed});

  final VoidCallback onPressed;

  static const label = 'Search, run or ask';

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shortcut = Keymap.of(context).label(Command.commandCenter);
    final text = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return ChromeButton(
      key: const Key('command center entry'),
      label: label,
      cursor: SystemMouseCursors.text,
      onPressed: onPressed,
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        child: Container(
          width: WsMetrics.widthCommandEntry,
          height: WsMetrics.heightCommandEntry,
          padding: const EdgeInsetsDirectional.only(start: 10, end: 9),
          decoration: BoxDecoration(
            color: hovered ? ws.hover : ws.field,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: text.copyWith(
                    height: WsMetrics.lhCompact / WsMetrics.fsCompact,
                  ),
                ),
              ),
              Text(
                shortcut,
                style: text.copyWith(
                  fontSize: WsMetrics.fsSmall,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
