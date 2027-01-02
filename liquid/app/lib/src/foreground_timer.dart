import 'dart:async';

import 'package:flutter/widgets.dart';

class ForegroundTimer(Duration wait, VoidCallback run, {bool restart = false}) {
  this {
    void fire() {
      cancel();
      run();
    }

    void arm() => _timer = Timer(wait, fire);
    bool visible(AppLifecycleState? state) =>
        state == null || state == .resumed || state == .inactive;
    var shown = visible(WidgetsBinding.instance.lifecycleState);
    _window = AppLifecycleListener(
      onStateChange: (state) {
        if (shown == visible(state)) return;
        shown = visible(state);
        if (!shown) {
          _timer?.cancel();
        } else if (restart) {
          arm();
        } else {
          fire();
        }
      },
    );
    if (shown) arm();
  }

  Timer? _timer;
  AppLifecycleListener? _window;

  void cancel() {
    _timer?.cancel();
    _window?.dispose();
    _window = null;
  }
}
