import 'package:flutter/foundation.dart';

class OneAtATime(final Future<void> Function() _read) {
  Future<void>? _running;
  var _again = false;

  Future<void> call() {
    _again = true;
    return _running ??= _run();
  }

  Future<void> _run() async {
    try {
      while (_again) {
        _again = false;
        await _read();
      }
    } finally {
      _running = null;
    }
  }
}

class WatchedValue<T>(super.value, {final VoidCallback? onWatched})
    extends ValueNotifier<T> {
  bool get watched => hasListeners;

  @override
  void addListener(VoidCallback listener) {
    final first = !hasListeners;
    super.addListener(listener);
    if (first) onWatched?.call();
  }
}
