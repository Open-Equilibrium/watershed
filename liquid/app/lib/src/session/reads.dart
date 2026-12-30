import 'package:flutter/foundation.dart';

class OwedRead(final Future<bool> Function() _read, {var bool _owed = false}) {
  Future<void>? _running;
  var _again = false;

  bool get awaited => _owed && !_again;

  void owe() => _owed = true;

  void settle() => _owed = _again = false;

  Future<void> again() => _owed ? call() : Future.value();

  Future<void> call() {
    _owed = _again = true;
    return _running ??= _run();
  }

  Future<void> _run() async {
    try {
      while (_again) {
        _again = false;
        if (await _read() && !_again) _owed = false;
      }
    } finally {
      _running = null;
    }
  }
}

class WatchedValue<T>(
  super.value, {
  final VoidCallback? onWatched,
  final VoidCallback? onUnwatched,
}) extends ValueNotifier<T> {
  bool get watched => hasListeners;

  @override
  void addListener(VoidCallback listener) {
    final first = !hasListeners;
    super.addListener(listener);
    if (first) onWatched?.call();
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) onUnwatched?.call();
  }
}
