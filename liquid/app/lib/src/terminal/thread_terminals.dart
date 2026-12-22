import 'package:flutter/foundation.dart';

import '../session/backend.dart';
import 'thread_terminal.dart';

class ThreadTerminals extends ChangeNotifier {
  ThreadTerminals(this._session, {required this.onError});

  static const max = 4;

  final SessionBackend _session;
  final ValueChanged<String> onError;
  final _terminals = <ThreadTerminal>[];
  ThreadTerminal? _active;

  List<ThreadTerminal> get terminals => List.unmodifiable(_terminals);
  ThreadTerminal? get active => _active;
  bool get full => _terminals.length >= max;

  Future<void> add() async {
    if (full) return;
    final taken = _terminals.map((terminal) => terminal.id).toSet();
    var number = 1;
    while (taken.contains('term-$number')) {
      number++;
    }
    await _open('term-$number');
  }

  Future<void> show(String id) async {
    final held = _terminals.where((terminal) => terminal.id == id).firstOrNull;
    if (held != null) return select(held);
    await _open(id);
  }

  Future<void> _open(String id) async {
    final terminal = ThreadTerminal(id, _session, onError: onError);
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
