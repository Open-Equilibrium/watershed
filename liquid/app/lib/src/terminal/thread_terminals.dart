import 'package:flutter/foundation.dart';

import '../session/backend.dart';
import 'thread_terminal.dart';

class ThreadTerminals {
  ThreadTerminals(
    this._session, {
    required this.onError,
    required this.onExit,
    this.running,
  });

  final SessionBackend _session;
  final ValueChanged<String> onError;
  final ValueChanged<String> onExit;
  final Future<bool>? Function(String id)? running;
  final _live = <String, ThreadTerminal>{};

  ThreadTerminal of(String id) => _live[id] ??= ThreadTerminal(
    id,
    _session,
    onError: onError,
    onExit: () => onExit(id),
    running: () => running?.call(id),
  );

  void drop(String id) => _live.remove(id)?.dispose();

  Future<void> close(String id) async {
    final terminal = of(id);
    _live.remove(id);
    await terminal.close();
  }

  void dispose() {
    for (final terminal in _live.values) {
      terminal.dispose();
    }
    _live.clear();
  }
}
