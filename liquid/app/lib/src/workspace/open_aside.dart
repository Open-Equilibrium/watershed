import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/session_menus.dart' show RowAction;

class OpensAside extends InheritedWidget {
  const OpensAside({super.key, required this.aside, required super.child});

  final void Function(VoidCallback open) aside;

  static void Function(VoidCallback open)? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<OpensAside>()?.aside;

  @override
  bool updateShouldNotify(OpensAside old) => old.aside != aside;
}

RowAction openInNewTab(BuildContext context, VoidCallback open) {
  final aside = OpensAside.maybeOf(context);
  return RowAction('Open in new tab', aside == null ? open : () => aside(open));
}

class OpensRow extends StatelessWidget {
  const OpensRow({
    super.key,
    required this.onOpen,
    this.onAside,
    required this.builder,
  });

  final VoidCallback onOpen;
  final VoidCallback? onAside;
  final Widget Function(BuildContext context, VoidCallback onTap) builder;

  static bool get _onMac => defaultTargetPlatform == TargetPlatform.macOS;

  @override
  Widget build(BuildContext context) {
    final aside = OpensAside.maybeOf(context);
    final beside = onAside ?? (aside == null ? null : () => aside(onOpen));
    if (beside == null) return builder(context, onOpen);
    return CallbackShortcuts(
      bindings: {
        SingleActivator(
          LogicalKeyboardKey.enter,
          meta: _onMac,
          control: !_onMac,
        ): beside,
      },
      child: GestureDetector(
        onTertiaryTapUp: (_) => beside(),
        child: builder(context, () {
          final keyboard = HardwareKeyboard.instance;
          final held = _onMac
              ? keyboard.isMetaPressed
              : keyboard.isControlPressed;
          held ? beside() : onOpen();
        }),
      ),
    );
  }
}
