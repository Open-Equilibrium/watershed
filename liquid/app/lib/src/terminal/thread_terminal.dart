import 'dart:async';
import 'dart:convert';

import 'package:flterm/flterm.dart' show TerminalConfig, TerminalController;
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart' show FocusNode;

import '../rust/api/terminal.dart';
import '../session/backend.dart';

String? terminalNumber(String id) =>
    RegExp(r'^term(?:inal)?-(\d+)').firstMatch(id)?.group(1);

String terminalLabel(String id) {
  final number = terminalNumber(id);
  return number == null ? id : 'Terminal $number';
}

class ThreadTerminal(
  final String id,
  final SessionBackend _session, {
  required final ValueChanged<String> onError,
  required final VoidCallback onExit,
  final void Function(String text, Future<void> back)? onLost,
  final Future<bool>? Function()? running,
}) {
  this {
    controller
      ..onOutput = _typed
      ..onResize = (cols, rows) => unawaited(resize(cols, rows));
  }

  final controller = TerminalController(
    config: const TerminalConfig(
      scrollbackMaxBytes: 10_000_000,
      kittyImageStorageLimit: 0,
    ),
  );
  final focus = FocusNode(debugLabel: 'terminal');
  final finding = ValueNotifier(false);

  void find(String query) {
    controller.search.search(query);
    if (query.isNotEmpty) controller.search.next();
  }

  void stepFind(int by) =>
      by > 0 ? controller.search.previous() : controller.search.next();

  void closeFind() {
    finding.value = false;
    controller.search.clear();
    focus.requestFocus();
  }

  String get findLabel {
    final search = controller.search;
    if (search.query == null) return '';
    final selected = search.selectedIndex;
    final total = search.totalMatches;
    return '${selected == null ? 0 : total - selected}/$total';
  }

  var _cols = 80;
  var _rows = 24;

  StreamSubscription<BridgeTerminalEvent>? _events;
  final _pending = <Uint8List>[];
  Future<void> _writes = Future.value();
  Completer<void>? _back;
  String? _lostTo;
  bool _shown = false;
  bool _opened = false;
  bool _attached = false;
  Future<void>? _opening;
  bool _disposed = false;

  String get label => terminalLabel(id);

  Future<void> attach() async {
    if (_attached) return;
    _attached = true;
    if (!_opened) {
      if (running?.call() case final running?) {
        if (!await running || _disposed) return;
        _opened = true;
      }
    }
    if (!_opened) {
      try {
        _opening = _session.terminalOpen(id, cols: _cols, rows: _rows);
        await _opening;
      } on Object catch (error) {
        _attached = false;
        onError('$label did not open: $error');
        return;
      } finally {
        _opening = null;
      }
      _opened = true;
    }
    if (!_attached || _disposed || _events != null) return;
    _events = _session
        .terminalEvents(id, cols: _cols, rows: _rows)
        .listen(
          _show,
          onError: (Object error) => _lost('$label failed: $error'),
          onDone: _ended,
        );
  }

  void _lost(String reason) {
    _lostTo = reason;
    _shown = false;
    _pending.clear();
    if (_back != null) return;
    final back = _back = Completer<void>();
    onLost?.call(reason, back.future);
  }

  void _returned() {
    _back?.complete();
    _back = null;
    _lostTo = null;
  }

  void _ended() {
    final reason =
        _lostTo ??
        '$label stopped receiving output. Reopen the panel to reconnect.';
    _returned();
    _events = null;
    _attached = false;
    _shown = false;
    _pending.clear();
    _clearScreen();
    onError(reason);
  }

  Future<void> resize(int cols, int rows) async {
    _cols = cols;
    _rows = rows;
    if (!_attached || !_opened) return;
    try {
      await _session.terminalResize(id, cols: cols, rows: rows);
    } on Object catch (error) {
      onError('$label did not resize: $error');
    }
  }

  void detach() {
    _attached = false;
    unawaited(_events?.cancel());
    _events = null;
    _returned();
  }

  Future<bool>? _closing;

  Future<bool> close() => _closing ??= _stop();

  Future<bool> _stop() async {
    try {
      await _opening;
      await _session.terminalClose(id);
      dispose();
      return true;
    } on Object catch (error) {
      _closing = null;
      onError('$label did not close: $error');
      return false;
    }
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    detach();
    SchedulerBinding.instance
      ..addPostFrameCallback((_) {
        controller.dispose();
        focus.dispose();
        finding.dispose();
      })
      ..scheduleFrame();
  }

  void _clearScreen() => controller.write(_bytes('\x1b[2J\x1b[3J\x1b[H'));

  void _show(BridgeTerminalEvent event) {
    if (_back != null) {
      _returned();
      unawaited(resize(_cols, _rows));
    }
    switch (event.kind) {
      case .snapshot:
        _clearScreen();
        controller.write(_bytes(event.text));
      case .output:
        controller.write(_bytes(event.text));
      case .cleared:
        controller.clear();
      case .error:
        onError('$label failed: ${event.text}');
      case .exited:
        onExit();
        return;
      case .closed || .activity:
        break;
    }
    final printed =
        event.kind == .output ||
        (event.kind == .snapshot && event.text.isNotEmpty);
    if (!_shown && printed) {
      _shown = true;
      if (_pending.isNotEmpty) {
        _write(.fromList([for (final bytes in _pending) ...bytes]));
      }
      _pending.clear();
    }
  }

  void type(String text) => _typed(_bytes(text));

  void _typed(Uint8List bytes) {
    if (_opened && !_attached || _back != null) return;
    if (_shown) {
      _write(bytes);
    } else {
      _pending.add(bytes);
    }
  }

  void _write(Uint8List bytes) => _writes = _writes.then((_) => _send(bytes));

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

  static Uint8List _bytes(String text) => .fromList(utf8.encode(text));
}
