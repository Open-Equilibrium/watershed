import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

class DoubleTap() {
  Timer? _again;
  Object? _last;

  bool follows(Object target) {
    final second = _last == target && (_again?.isActive ?? false);
    _again?.cancel();
    _last = target;
    _again = second ? null : Timer(kDoubleTapTimeout, () {});
    return second;
  }

  void dispose() => _again?.cancel();
}

class const OncePerActivation({super.key, required final Widget child})
    extends StatefulWidget {
  static bool repeats(BuildContext context) =>
      context.findAncestorStateOfType<_OncePerActivationState>()?._repeats ??
      false;

  @override
  State<OncePerActivation> createState() => _OncePerActivationState();
}

class _OncePerActivationState() extends State<OncePerActivation> {
  Timer? _again;
  Object? _last;
  var _same = false;

  bool get _repeats => _same && (_again?.isActive ?? false);

  @override
  void initState() {
    super.initState();
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointed);
    HardwareKeyboard.instance.addHandler(_keyed);
  }

  @override
  void dispose() {
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointed);
    HardwareKeyboard.instance.removeHandler(_keyed);
    _again?.cancel();
    super.dispose();
  }

  void _began(Object? at, {required bool same}) {
    _same = same;
    _last = at;
    _again?.cancel();
    _again = Timer(kDoubleTapTimeout, () {});
  }

  void _pointed(PointerEvent event) {
    if (event is! PointerDownEvent) return;
    final last = _last;
    final near =
        last is Offset && (last - event.position).distance < kTouchSlop;
    _began(event.position, same: near && (_again?.isActive ?? false));
  }

  bool _keyed(KeyEvent event) {
    const activating = <LogicalKeyboardKey>[.enter, .numpadEnter, .space];
    if (event is KeyUpEvent || !activating.contains(event.logicalKey)) {
      return false;
    }
    final at = FocusManager.instance.primaryFocus;
    final again = _last == at && (_again?.isActive ?? false);
    _began(at, same: event is KeyRepeatEvent || again);
    return false;
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
