import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

class const FoldKeys({
  super.key,
  required final bool? open,
  required final VoidCallback onToggle,
  required final Widget child,
}) extends StatelessWidget {
  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final opens = switch (event.logicalKey) {
      .arrowRight => true,
      .arrowLeft => false,
      _ => null,
    };
    if (open == null || opens == null || event is KeyUpEvent) return .ignored;
    if (open != opens) onToggle();
    return .handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _key,
    child: child,
  );
}
