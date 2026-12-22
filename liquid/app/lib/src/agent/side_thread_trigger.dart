import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../menu.dart';
import 'chat_settings.dart';

class SideThreadTrigger extends StatelessWidget {
  const SideThreadTrigger({
    super.key,
    required this.onOpen,
    required this.builder,
  });

  final ValueChanged<SideThreadIntent>? onOpen;
  final Widget Function(BuildContext context, VoidCallback? open) builder;

  Future<void> _menu(
    BuildContext context,
    Offset at,
    ValueChanged<SideThreadIntent> open,
  ) async {
    final chosen = await showContextMenu<SideThreadIntent>(
      context,
      at,
      (choose) => [
        MenuRow(
          label: 'Open in side panel',
          onTap: () => choose(SideThreadIntent.panel),
        ),
        MenuRow(
          label: 'Open in main view',
          onTap: () => choose(SideThreadIntent.main),
        ),
      ],
    );
    if (chosen != null) open(chosen);
  }

  @override
  Widget build(BuildContext context) {
    final open = onOpen;
    if (open == null) return builder(context, null);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
            open(SideThreadIntent.alternate),
      },
      child: GestureDetector(
        excludeFromSemantics: true,
        onTertiaryTapUp: (_) => open(SideThreadIntent.alternate),
        onSecondaryTapUp: (details) =>
            _menu(context, details.globalPosition, open),
        child: builder(
          context,
          () => open(
            HardwareKeyboard.instance.isMetaPressed
                ? SideThreadIntent.alternate
                : SideThreadIntent.primary,
          ),
        ),
      ),
    );
  }
}
