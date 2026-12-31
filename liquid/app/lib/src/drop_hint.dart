import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const DropScope({
  super.key,
  required final bool blocked,
  required super.child,
}) extends InheritedWidget {
  static bool blockedOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<DropScope>()?.blocked ?? false;

  static bool accepts(BuildContext context) =>
      !blockedOf(context) &&
      Visibility.of(context) &&
      (ModalRoute.isCurrentOf(context) ?? true);

  static void exit(BuildContext context, VoidCallback leave) {
    final binding = WidgetsBinding.instance;
    if (binding.schedulerPhase != SchedulerPhase.persistentCallbacks) {
      return leave();
    }
    binding.addPostFrameCallback((_) {
      if (context.mounted) leave();
    });
  }

  @override
  bool updateShouldNotify(DropScope old) => blocked != old.blocked;
}

class const DropHint({
  super.key,
  required final IconData icon,
  required final String text,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return IgnorePointer(
      child: Container(
        margin: const .all(WsMetrics.space2),
        decoration: roundedBox(ws.card, border: ws.accent),
        child: Column(
          mainAxisAlignment: .center,
          spacing: WsMetrics.space3,
          children: [
            Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
            Text(text, textAlign: .center),
          ],
        ),
      ),
    );
  }
}
