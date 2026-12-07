import 'package:flutter/foundation.dart';

import '../session/backend.dart';
import 'thread_terminal.dart';

/// The terminals of one thread, as T3 Code lists them: at most four, numbered from the lowest free
/// number.
class ThreadTerminals extends ChangeNotifier {
  ThreadTerminals(this._session, {required this.onError});

  /// T3 Code's limit of terminals per group (MAX_TERMINALS_PER_GROUP).
  static const max = 4;

  final SessionBackend _session;
  final ValueChanged<String> onError;
  final _terminals = <ThreadTerminal>[];
  ThreadTerminal? _active;

  List<ThreadTerminal> get terminals => List.unmodifiable(_terminals);
  ThreadTerminal? get active => _active;
  bool get full => _terminals.length >= max;

  /// Opens the next free terminal and makes it the active one.
  Future<void> add() async {
    if (full) return;
    final taken = _terminals.map((terminal) => terminal.id).toSet();
    var number = 1;
    while (taken.contains('term-$number')) {
      number++;
    }
    final terminal = ThreadTerminal('term-$number', _session, onError: onError);
    _terminals.add(terminal);
    _active = terminal;
    notifyListeners();
    await terminal.open();
  }

  void select(ThreadTerminal terminal) {
    if (!_terminals.contains(terminal) || identical(_active, terminal)) return;
    _active = terminal;
    notifyListeners();
  }

  /// Removes the terminal and closes its shell on the host.
  Future<void> close(ThreadTerminal terminal) async {
    final index = _terminals.indexOf(terminal);
    if (index < 0) return;
    _terminals.removeAt(index);
    if (identical(_active, terminal)) {
      _active = _terminals.isEmpty
          ? null
          : _terminals[index.clamp(0, _terminals.length - 1)];
    }
    notifyListeners();
    await terminal.close();
  }

  @override
  void dispose() {
    for (final terminal in _terminals) {
      terminal.dispose();
    }
    _terminals.clear();
    super.dispose();
  }
}
