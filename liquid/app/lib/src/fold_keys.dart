import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

class const FoldKeys({
  super.key,
  required final bool? open,
  required final VoidCallback onToggle,
  required final Widget child,
}) extends StatelessWidget {
  KeyEventResult _key(FocusNode node, KeyEvent event) {
    final folds = switch (event.logicalKey) {
      .arrowRight => open == false,
      .arrowLeft => open == true,
      _ => false,
    };
    if (event is! KeyDownEvent || !folds) return .ignored;
    onToggle();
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
