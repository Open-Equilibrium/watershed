import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/session_menus.dart' show RowAction;

class const OpensAside({
  super.key,
  required final void Function(VoidCallback open) aside,
  required super.child,
}) extends InheritedWidget {
  static void Function(VoidCallback open)? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<OpensAside>()?.aside;

  @override
  bool updateShouldNotify(OpensAside old) => old.aside != aside;
}

RowAction openInNewTab(BuildContext context, VoidCallback open) {
  final aside = OpensAside.maybeOf(context);
  return RowAction('Open in new tab', aside == null ? open : () => aside(open));
}

class const OpensRow({
  super.key,
  required final VoidCallback onOpen,
  final VoidCallback? onAside,
  required final Widget Function(BuildContext context, VoidCallback onTap)
  builder,
}) extends StatelessWidget {
  static bool get _onMac => defaultTargetPlatform == .macOS;

  @override
  Widget build(BuildContext context) {
    final aside = OpensAside.maybeOf(context);
    final beside = onAside ?? (aside == null ? null : () => aside(onOpen));
    if (beside == null) return builder(context, onOpen);
    return CallbackShortcuts(
      bindings: {
        SingleActivator(.enter, meta: _onMac, control: !_onMac): beside,
      },
      child: GestureDetector(
        excludeFromSemantics: true,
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
