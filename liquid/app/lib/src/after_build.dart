import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'shortcuts/paste_keys.dart';

void protectSearchOrigin() {
  final origin = primaryFocus;
  if (origin == null) return;
  KeyEventResult guard(KeyEvent event) {
    if (primaryFocus != origin || event is KeyUpEvent) return .ignored;
    return event.character != null ||
            event.logicalKey == .backspace ||
            event.logicalKey == .delete ||
            event.logicalKey == .enter ||
            event.logicalKey == .numpadEnter ||
            isPaste(event)
        ? .handled
        : .ignored;
  }

  final manager = FocusManager.instance;
  manager.addEarlyKeyEventHandler(guard);
  WidgetsBinding.instance.addPostFrameCallback(
    (_) => manager.removeEarlyKeyEventHandler(guard),
  );
}

extension AfterBuild on State {
  void afterBuild(VoidCallback run) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) run();
      });
}

mixin FocusOnOpen<T extends StatefulWidget> on State<T> {
  FocusNode get initialFocus;

  @override
  void initState() {
    super.initState();
    afterBuild(initialFocus.requestFocus);
  }

  @override
  void dispose() {
    initialFocus.dispose();
    super.dispose();
  }
}
