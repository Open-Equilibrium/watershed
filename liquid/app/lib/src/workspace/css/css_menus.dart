import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';

import 'css_box.dart';
import 'css_events.dart';
import 'css_input.dart';
import 'css_value.dart';

const _on = 'onContextMenu';

final class CssMenus(final CssInput input) {
  final yields = ValueNotifier(false);
  Timer? _long;
  bool _asked = false;

  bool get asked => _asked;

  void down(PointerDownEvent event) {
    stop();
    _asked = yields.value = false;
    final hit = input.scene.hit(event.localPosition);
    if (hit == null || !input.events.hears(hit, _on)) return;
    void ask([int button = 0]) =>
        _ask(hit, event.localPosition, input.pointed(event, button));
    final second = event.buttons == kSecondaryButton;
    if (second ||
        event.kind == .mouse &&
            defaultTargetPlatform == .macOS &&
            HardwareKeyboard.instance.isControlPressed) {
      return ask(second ? 2 : 0);
    }
    if (event.kind != .touch) return;
    _long = Timer(kLongPressTimeout, () {
      if (!input.touch.far) ask();
    });
  }

  bool wants(Box box, String name) =>
      name == 'ContextMenu' && input.events.hears(box, _on);

  void key(Box box) {
    final middle = box.global + box.size.center(.zero);
    _ask(box, middle, {
      ...input.pointAt(middle),
      'pointerType': 'mouse',
      'button': -1,
      'buttons': 0,
    });
  }

  void _ask(Box box, Offset at, Json value) {
    _asked = yields.value = true;
    input.events.send([
      CssStep(_on, input.now(box), at: at, value: value),
    ], then: ({required refused}) => yields.value = refused);
  }

  void stop() {
    _long?.cancel();
    _long = null;
  }
}
