import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import 'chat_settings.dart';

class const SideThreadTrigger({
  super.key,
  required final ValueChanged<SideThreadIntent>? onOpen,
  required final Widget Function(BuildContext context, VoidCallback? open)
  builder,
}) extends StatelessWidget {
  Future<void> _menu(
    BuildContext context,
    Offset at,
    ValueChanged<SideThreadIntent> open,
  ) async {
    final chosen = await showContextMenu<SideThreadIntent>(
      context,
      at,
      (choose) => [
        MenuRow(label: 'Open in side panel', onTap: () => choose(.panel)),
        MenuRow(label: 'Open in main view', onTap: () => choose(.main)),
      ],
    );
    if (chosen != null) open(chosen);
  }

  @override
  Widget build(BuildContext context) {
    final open = onOpen;
    if (open == null) return builder(context, null);
    return CallbackShortcuts(
      bindings: {withLead(.enter): () => open(.alternate)},
      child: MenuGesture(
        excludeFromSemantics: true,
        onTertiaryTapUp: (_) => open(.alternate),
        onSecondaryTapUp: (details) =>
            _menu(context, details.globalPosition, open),
        child: builder(
          context,
          () => open(
            HardwareKeyboard.instance.isLeadPressed ? .alternate : .primary,
          ),
        ),
      ),
    );
  }
}
