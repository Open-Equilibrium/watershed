import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';

class const DocumentFind({
  super.key,
  final String hint = 'Find in the document',
  final String closeTooltip = 'Close',
  final int? matches,
  final TextEditingController? controller,
  final FocusNode? focusNode,
  final bool autofocus = false,
  required final String label,
  required final ValueChanged<String> onQuery,
  required final ValueChanged<int> onStep,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final steppable = matches == null || matches! > 0;
    return CallbackShortcuts(
      bindings: {const SingleActivator(.escape): onClose},
      child: DecoratedBox(
        decoration: roundedBox(ws.subtle),
        child: Padding(
          padding: const .symmetric(
            horizontal: WsMetrics.space2,
            vertical: WsMetrics.space1,
          ),
          child: Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space1,
            children: [
              SizedBox(
                width: 180,
                child: TextField(
                  key: const Key('document find field'),
                  controller: controller,
                  focusNode: focusNode,
                  autofocus: autofocus,
                  onChanged: onQuery,
                  onSubmitted: (_) =>
                      onStep(HardwareKeyboard.instance.isShiftPressed ? -1 : 1),
                  onEditingComplete: () {},
                  style: TextStyle(fontSize: WsMetrics.fsCompact),
                  decoration: .collapsed(hintText: hint),
                ),
              ),
              Told(
                label,
                container: true,
                child: Text(
                  label,
                  style: compactStyle(matches == 0 ? ws.danger : ws.textMuted),
                ),
              ),
              LiquidIconButton(
                key: const Key('document find previous'),
                icon: LucideIcons.chevronUp,
                tooltip: 'Previous match',
                disabledReason: 'No matches.',
                onPressed: steppable ? () => onStep(-1) : null,
              ),
              LiquidIconButton(
                key: const Key('document find next'),
                icon: LucideIcons.chevronDown,
                tooltip: 'Next match',
                disabledReason: 'No matches.',
                onPressed: steppable ? () => onStep(1) : null,
              ),
              LiquidIconButton(
                key: const Key('document find close'),
                icon: LucideIcons.x,
                tooltip: closeTooltip,
                onPressed: onClose,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
