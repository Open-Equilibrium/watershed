import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'keymap.dart';

const revealDelay = Duration(milliseconds: 600);

class const ShortcutReveal({
  super.key,
  required final bool liquid,
  required final Widget child,
}) extends StatefulWidget {
  static bool shown(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Shown>()?.notifier?.value ??
      false;

  @override
  State<ShortcutReveal> createState() => _ShortcutRevealState();
}

class _ShortcutRevealState() extends State<ShortcutReveal> {
  final _shown = ValueNotifier(false);
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_key);
  }

  @override
  void didUpdateWidget(ShortcutReveal old) {
    super.didUpdateWidget(old);
    if (old.liquid != widget.liquid) {
      _timer?.cancel();
      _shown.value = false;
    }
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_key);
    _timer?.cancel();
    _shown.dispose();
    super.dispose();
  }

  bool _key(KeyEvent event) {
    final key = event.logicalKey;
    final reveals = widget.liquid
        ? key == liquidKey
        : key == .metaLeft || key == .metaRight;
    final handled = widget.liquid && key == liquidKey;
    if (event is KeyRepeatEvent) return handled;
    _timer?.cancel();
    if (event is KeyDownEvent &&
        reveals &&
        HardwareKeyboard.instance.logicalKeysPressed.length == 1) {
      _timer = Timer(revealDelay, () => _shown.value = true);
    } else {
      _shown.value = false;
    }
    return handled;
  }

  @override
  Widget build(BuildContext context) =>
      _Shown(notifier: _shown, child: widget.child);
}

class const _Shown({required super.notifier, required super.child})
    extends InheritedNotifier<ValueNotifier<bool>>;
