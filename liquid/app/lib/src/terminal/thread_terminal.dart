import 'dart:async';
import 'dart:convert';

import 'package:flterm/flterm.dart' show TerminalController;
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

import '../rust/api/terminal.dart';
import '../session/backend.dart';

/// One terminal of a thread: T3 Code's shell over the bridge, drawn by flterm (ADR-0351).
class ThreadTerminal {
  ThreadTerminal(this.id, this._session, {required this.onError}) {
    controller
      ..onOutput = _typed
      ..onResize = (cols, rows) => unawaited(resize(cols, rows));
  }

  /// T3 Code's terminal id, such as `term-1`.
  final String id;
  final SessionBackend _session;
  final ValueChanged<String> onError;
  final TerminalController controller = TerminalController();

  static const _cols = 80;
  static const _rows = 24;

  StreamSubscription<BridgeTerminalEvent>? _events;
  // Typed input waits here until the shell has printed, since a write before that made zsh exit.
  final _pending = <Uint8List>[];
  bool _shown = false;

  /// T3 Code's name for the terminal, such as `Terminal 1`.
  String get label {
    final number = RegExp(r'^term(?:inal)?-(\d+)').firstMatch(id)?.group(1);
    return number == null ? id : 'Terminal $number';
  }

  Future<void> open() async {
    try {
      await _session.terminalOpen(id, cols: _cols, rows: _rows);
    } on Object catch (error) {
      onError('$label did not open: $error');
      return;
    }
    _events = _session
        .terminalEvents(id, cols: _cols, rows: _rows)
        .listen(
          _show,
          onError: (Object error) => onError('$label failed: $error'),
        );
  }

  Future<void> resize(int cols, int rows) async {
    try {
      await _session.terminalResize(id, cols: cols, rows: rows);
    } on Object catch (error) {
      onError('$label did not resize: $error');
    }
  }

  /// Closes the terminal on the host, which ends its shell and deletes its history.
  Future<void> close() async {
    dispose();
    try {
      await _session.terminalClose(id);
    } on Object catch (error) {
      onError('$label did not close: $error');
    }
  }

  /// Stops following the terminal and frees its view's controller once the view has left the tree.
  /// The host's shell keeps running, so a thread that opens again shows its history.
  void dispose() {
    unawaited(_events?.cancel());
    _events = null;
    SchedulerBinding.instance.addPostFrameCallback((_) => controller.dispose());
  }

  void _show(BridgeTerminalEvent event) {
    switch (event.kind) {
      case BridgeTerminalKind.snapshot || BridgeTerminalKind.output:
        controller.write(_bytes(event.text));
      case BridgeTerminalKind.cleared:
        controller.clear();
      case BridgeTerminalKind.error:
        onError('$label failed: ${event.text}');
      case BridgeTerminalKind.exited ||
          BridgeTerminalKind.closed ||
          BridgeTerminalKind.activity:
        break;
    }
    final printed =
        event.kind == BridgeTerminalKind.output ||
        (event.kind == BridgeTerminalKind.snapshot && event.text.isNotEmpty);
    if (!_shown && printed) {
      _shown = true;
      for (final bytes in _pending) {
        unawaited(_send(bytes));
      }
      _pending.clear();
    }
  }

  /// Types [text] into the shell, after its first output as typed input is.
  void type(String text) => _typed(_bytes(text));

  void _typed(Uint8List bytes) {
    if (_shown) {
      unawaited(_send(bytes));
    } else {
      _pending.add(bytes);
    }
  }

  Future<void> _send(Uint8List bytes) async {
    try {
      await _session.terminalWrite(
        id,
        utf8.decode(bytes, allowMalformed: true),
      );
    } on Object catch (error) {
      onError('$label did not take input: $error');
    }
  }

  static Uint8List _bytes(String text) => Uint8List.fromList(utf8.encode(text));
}
