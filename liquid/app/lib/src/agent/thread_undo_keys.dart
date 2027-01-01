import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../editing/line_field.dart' show inTextField;
import '../owns.dart';
import '../session/thread_undo.dart';
import '../shortcuts/keymap.dart';
import 'terminal_panel.dart';

const _undoTime = Duration(seconds: 5);

class const ThreadUndoKeys({
  super.key,
  required final ThreadUndo undo,
  required final bool Function() paged,
  required final Listenable? edits,
  required final Widget child,
}) extends StatefulWidget {
  static bool get typing {
    final at = primaryFocus?.context;
    return inTextField(at) ||
        at?.findAncestorWidgetOfExactType<TerminalPanel>() != null;
  }

  @override
  State<ThreadUndoKeys> createState() => _ThreadUndoKeysState();
}

class const _UndoThreadIntent() extends Intent;

class _ThreadUndoKeysState() extends State<ThreadUndoKeys> with Owns {
  Timer? _expiry;

  @override
  void initState() {
    super.initState();
    listen(widget.undo, _offered);
    listen(widget.edits, () => widget.undo.ownsKey = false);
    HardwareKeyboard.instance.addHandler(_pressed);
  }

  @override
  void dispose() {
    _expiry?.cancel();
    HardwareKeyboard.instance.removeHandler(_pressed);
    super.dispose();
  }

  void _offered() {
    _expiry?.cancel();
    _expiry = widget.undo.offered ? Timer(_undoTime, widget.undo.expire) : null;
  }

  static final _modifiers = {
    LogicalKeyboardKey.metaLeft,
    LogicalKeyboardKey.metaRight,
    LogicalKeyboardKey.shiftLeft,
    LogicalKeyboardKey.shiftRight,
    LogicalKeyboardKey.altLeft,
    LogicalKeyboardKey.altRight,
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.controlRight,
  };

  bool _pressed(KeyEvent event) {
    final key = event.logicalKey;
    if (event is KeyDownEvent &&
        !_modifiers.contains(key) &&
        !(key == .keyZ && HardwareKeyboard.instance.isLeadPressed)) {
      widget.undo.ownsKey = false;
    }
    return false;
  }

  bool _takes() =>
      widget.undo.offered &&
      (widget.undo.ownsKey || !widget.paged() && !ThreadUndoKeys.typing);

  @override
  Widget build(BuildContext context) => Shortcuts(
    shortcuts: {withLead(.keyZ): const _UndoThreadIntent()},
    child: Actions(
      actions: {_UndoThreadIntent: _UndoThread(widget.undo, _takes)},
      child: widget.child,
    ),
  );
}

class _UndoThread(final ThreadUndo _undo, final bool Function() _takes)
    extends Action<_UndoThreadIntent> {
  @override
  bool isEnabled(_UndoThreadIntent intent) => _takes();

  @override
  void invoke(_UndoThreadIntent intent) => unawaited(_undo.undoLatest());
}
