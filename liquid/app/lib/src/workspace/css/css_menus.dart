import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';

import 'css_box.dart';
import 'css_events.dart';
import 'css_input.dart';
import 'css_value.dart';

const _on = 'onContextMenu';

enum MenuTurn() {
  usual,
  asking,
  refused,
}

final class CssMenus(final CssInput input) {
  final turn = ValueNotifier(MenuTurn.usual);
  Timer? _long;
  VoidCallback? _later;
  bool _asked = false;
  int _press = 0;

  bool get asked => _asked;

  void once(VoidCallback act) {
    if (_asked) return;
    final waits = (_long?.isActive ?? false) && !input.touch.far;
    waits ? _later = act : act();
  }

  void up() {
    stop();
    final press = _press;
    scheduleMicrotask(() {
      if (press == _press) _asked = false;
    });
  }

  void settle() {
    _later?.call();
    _later = null;
  }

  void shut() {
    for (final text in input.texts.values) {
      text.shut();
    }
  }

  void down(PointerDownEvent event) {
    stop();
    if (turn.value == .refused) shut();
    _press++;
    _later = null;
    _asked = false;
    turn.value = .usual;
    final hit = input.scene.hit(event.localPosition);
    if (hit == null || !input.events.hears(hit, _on)) return;
    void ask([int button = 0]) =>
        _ask(hit, event.localPosition, input.pointed(event, button));
    final second = event.buttons == kSecondaryButton;
    if (second ||
        event.kind == .mouse &&
            defaultTargetPlatform == .macOS &&
            HardwareKeyboard.instance.isControlPressed) {
      _asked = true;
      return ask(second ? 2 : 0);
    }
    if (event.kind != .touch) return;
    _long = Timer(kLongPressTimeout, () {
      if (input.touch.far || input.inner.pulls) return;
      _asked = true;
      ask();
    });
  }

  bool wants(Box box, String name) =>
      name == 'ContextMenu' && input.events.hears(box, _on);

  void key(Box box) {
    _press++;
    final middle = box.global + box.size.center(.zero);
    _ask(box, middle, {
      ...input.pointAt(middle),
      'pointerType': 'mouse',
      'button': -1,
      'buttons': 0,
    });
  }

  void _ask(Box box, Offset at, Json value) {
    final press = _press;
    turn.value = .asking;
    input.events.send(
      [CssStep(_on, input.now(box), at: at, value: value)],
      then: ({required refused}) {
        if (press == _press) turn.value = refused ? .refused : .usual;
      },
    );
  }

  void stop() {
    _long?.cancel();
    _long = null;
  }
}
