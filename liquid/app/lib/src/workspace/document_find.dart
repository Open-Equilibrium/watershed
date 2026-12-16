import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class DocumentFind extends StatelessWidget {
  const DocumentFind({
    super.key,
    this.hint = 'Find in the document',
    this.closeTooltip = 'Close',
    this.matches,
    this.controller,
    this.focusNode,
    this.autofocus = false,
    required this.label,
    required this.onQuery,
    required this.onStep,
    required this.onClose,
  });

  final String hint;

  final String closeTooltip;

  final int? matches;

  final TextEditingController? controller;

  final FocusNode? focusNode;

  final bool autofocus;

  final String label;

  final ValueChanged<String> onQuery;

  final ValueChanged<int> onStep;

  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final steppable = matches == null || matches! > 0;
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space2,
            vertical: WsMetrics.space1,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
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
                  decoration: InputDecoration.collapsed(hintText: hint),
                ),
              ),
              Semantics(
                liveRegion: true,
                container: true,
                child: Text(
                  label,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: matches == 0 ? ws.danger : ws.textMuted,
                  ),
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
