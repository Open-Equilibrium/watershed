import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../listening.dart';
import '../session/thread_undo.dart';
import '../terminal/terminal_panel.dart';

const _undoTime = Duration(seconds: 5);

class ThreadUndoKeys extends StatefulWidget {
  const ThreadUndoKeys({
    super.key,
    required this.undo,
    required this.paged,
    required this.edits,
    required this.child,
  });

  final ThreadUndo undo;
  final bool Function() paged;
  final Listenable? edits;
  final Widget child;

  @override
  State<ThreadUndoKeys> createState() => _ThreadUndoKeysState();
}

class _UndoThreadIntent extends Intent {
  const _UndoThreadIntent();
}

class _ThreadUndoKeysState extends State<ThreadUndoKeys> with Listening {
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
        !(key == LogicalKeyboardKey.keyZ &&
            HardwareKeyboard.instance.isMetaPressed)) {
      widget.undo.ownsKey = false;
    }
    return false;
  }

  static bool get _typing {
    final at = primaryFocus?.context;
    return at?.findAncestorWidgetOfExactType<EditableText>() != null ||
        at?.findAncestorWidgetOfExactType<TerminalPanel>() != null;
  }

  bool _takes() =>
      widget.undo.offered &&
      (widget.undo.ownsKey || !widget.paged() && !_typing);

  @override
  Widget build(BuildContext context) => Shortcuts(
    shortcuts: const {
      SingleActivator(LogicalKeyboardKey.keyZ, meta: true): _UndoThreadIntent(),
    },
    child: Actions(
      actions: {_UndoThreadIntent: _UndoThread(widget.undo, _takes)},
      child: widget.child,
    ),
  );
}

class _UndoThread extends Action<_UndoThreadIntent> {
  _UndoThread(this._undo, this._takes);

  final ThreadUndo _undo;
  final bool Function() _takes;

  @override
  bool isEnabled(_UndoThreadIntent intent) => _takes();

  @override
  void invoke(_UndoThreadIntent intent) => unawaited(_undo.undoLatest());
}
