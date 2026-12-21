import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../app_view.dart' show AppSend;
import 'css_box.dart';
import 'css_scene.dart';
import 'css_value.dart';

const _hover = 1;
const _active = 2;
const _focus = 4 | 8 | 16;

final class CssInput {
  CssInput({required this.scene, required this.send, required this.restyle});

  final Scene scene;
  final AppSend send;
  final void Function() restyle;
  final _nodes = <int, FocusNode>{};
  var _hovered = <Box>[];
  Box? _pressed;
  Box? _captured;
  Box? _focused;
  var _keyboard = false;
  (int, Object?)? _move;
  var _moving = false;
  MouseCursor cursor = MouseCursor.defer;

  Json get states => {
    'hover': [for (final box in _hovered) ?box.id],
    'active': [for (final box in _chain(_pressed)) ?box.id],
    'focus': _focused?.id,
    'keyboard': _keyboard,
  };

  FocusNode focusOf(Box box) => _nodes.putIfAbsent(box.id!, FocusNode.new);

  void rebind() {
    final byId = {for (final box in scene.root!.all) ?box.id: box};
    _hovered = [for (final box in _hovered) ?byId[box.id]];
    _pressed = byId[_pressed?.id];
    _captured = byId[_captured?.id];
    _focused = byId[_focused?.id];
  }

  bool keyed(KeyEvent event) {
    _keyboard = event is KeyDownEvent || _keyboard;
    return false;
  }

  void dispose() {
    _move = null;
    for (final node in _nodes.values) {
      node.dispose();
    }
  }

  Iterable<Box> _chain(Box? box) sync* {
    for (var up = box; up != null; up = up.parent) {
      yield up;
    }
  }

  (Box, int)? _listener(Box? box, List<String> names) {
    for (final up in _chain(box)) {
      if (up.disabled) return null;
      for (final name in names) {
        if (up.handler(name) case final handler?) return (up, handler);
      }
    }
    return null;
  }

  Json _details(Box box, Offset at) {
    final local = scene.toLocal(box, at);
    final keys = HardwareKeyboard.instance;
    return {
      'x': _round(local.dx),
      'y': _round(local.dy),
      'width': _round(box.size.width),
      'height': _round(box.size.height),
      'shiftKey': keys.isShiftPressed,
      'metaKey': keys.isMetaPressed,
      'ctrlKey': keys.isControlPressed,
      'altKey': keys.isAltPressed,
    };
  }

  double _round(double value) => (value * 100).roundToDouble() / 100;

  void _emit(Box? box, List<String> names, Offset at, [Json extra = const {}]) {
    if (_listener(box, names) case (final held, final handler)) {
      send(handler, {..._details(held, at), ...extra});
    }
  }

  static const _cursors = <String, MouseCursor>{
    'pointer': SystemMouseCursors.click,
    'text': SystemMouseCursors.text,
    'move': SystemMouseCursors.move,
    'grab': SystemMouseCursors.grab,
    'grabbing': SystemMouseCursors.grabbing,
    'crosshair': SystemMouseCursors.precise,
    'not-allowed': SystemMouseCursors.forbidden,
    'wait': SystemMouseCursors.wait,
    'progress': SystemMouseCursors.progress,
    'help': SystemMouseCursors.help,
    'zoom-in': SystemMouseCursors.zoomIn,
    'zoom-out': SystemMouseCursors.zoomOut,
    'none': SystemMouseCursors.none,
    'ew-resize': SystemMouseCursors.resizeLeftRight,
    'ns-resize': SystemMouseCursors.resizeUpDown,
    'col-resize': SystemMouseCursors.resizeColumn,
    'row-resize': SystemMouseCursors.resizeRow,
  };

  void hover(Offset? at) {
    final hit = at == null ? null : scene.hit(at);
    cursor = _cursors[hit?.style.str('cursor')] ?? MouseCursor.defer;
    final next = _chain(hit).toList();
    if (next.length == _hovered.length &&
        (next.isEmpty || identical(next.first, _hovered.first))) {
      return;
    }
    final before = _hovered;
    _hovered = next;
    for (final box in before.where((box) => !next.contains(box))) {
      if (box.handler('onPointerLeave') case final handler?) {
        send(handler, _details(box, at ?? Offset.zero));
      }
    }
    for (final box in next.where((box) => !before.contains(box))) {
      if (box.handler('onPointerEnter') case final handler?) {
        send(handler, _details(box, at!));
      }
    }
    _changed(before, next, _hover);
  }

  void _changed(Iterable<Box> before, Iterable<Box> next, int state) {
    Set<int?> ids(Iterable<Box> boxes) => {
      for (final box in boxes)
        if (box.sensitive & state != 0) box.id,
    };
    if (!setEquals(ids(before), ids(next))) restyle();
  }

  void down(PointerDownEvent event) {
    if (event.buttons != kPrimaryButton) return;
    _keyboard = false;
    final hit = scene.hit(event.localPosition);
    _pressed = hit;
    _captured = _listener(hit, [
      'onPointerMove',
      'onPointerUp',
      'onPointerDown',
    ])?.$1;
    final target = _chain(hit).where(focusable).firstOrNull;
    if (target != null && !widgets.contains(target.tag)) {
      _nodes[target.id]?.requestFocus();
    } else if (target == null) {
      _nodes[_focused?.id]?.unfocus();
    }
    _emit(hit, ['onPointerDown'], event.localPosition);
    _changed(const [], _chain(hit), _active);
  }

  void move(PointerEvent event) {
    hover(event.localPosition);
    final target = _captured ?? _hovered.firstOrNull;
    if (_listener(target, ['onPointerMove']) case (final box, final handler)) {
      _move = (
        handler,
        {..._details(box, event.localPosition), 'buttons': event.buttons},
      );
      _flushMove();
    }
  }

  void _flushMove() {
    if (_moving) return;
    _moving = true;
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      _moving = false;
      if (_move case (final handler, final value)) {
        send(handler, value);
      }
      _move = null;
    });
  }

  DateTime _clicked = DateTime(0);

  void up(PointerUpEvent event) {
    final pressed = _pressed;
    final captured = _captured;
    _pressed = null;
    _captured = null;
    if (pressed == null) return;
    final at = event.localPosition;
    _emit(captured ?? pressed, ['onPointerUp'], at);
    _changed(_chain(pressed), const [], _active);
    final released = _chain(scene.hit(at)).toSet();
    final common = _chain(pressed).where(released.contains).firstOrNull;
    if (common == null) return;
    click(common, at);
    final now = DateTime.now();
    if (now.difference(_clicked) < kDoubleTapTimeout) {
      _emit(common, ['onDoubleClick'], at);
    }
    _clicked = now;
  }

  void cancel() {
    final pressed = _pressed;
    _pressed = null;
    _captured = null;
    _changed(_chain(pressed), const [], _active);
  }

  void click(Box box, Offset at) {
    _emit(box, ['onClick'], at);
    final button = _chain(box).where((up) => up.tag == 'button').firstOrNull;
    if (button != null &&
        !button.disabled &&
        button.props['type'] != 'button') {
      final form = _chain(button).where((up) => up.tag == 'form').firstOrNull;
      _emit(form, ['onSubmit'], at);
    }
    final label = _chain(box).where((up) => up.tag == 'label').firstOrNull;
    if (label == null || widgets.contains(box.tag)) return;
    final target = label.props['htmlFor'];
    final field = scene.widgetBoxes
        .where(
          (field) => target == null
              ? field.within(label)
              : field.props['id'] == target,
        )
        .firstOrNull;
    if (field == null) return;
    if (field.ticks) {
      toggle(field);
    } else {
      _nodes[field.id]?.requestFocus();
    }
  }

  void toggle(Box field) => _emit(
    field,
    ['onChange', 'onInput', 'onClick'],
    Offset.zero,
    {
      'checked':
          field.props['type'] == 'radio' || field.props['checked'] != true,
      'value': field.props['value'],
    },
  );

  void changed(Box field, String value) {
    _emit(field, ['onInput'], Offset.zero, {'value': value});
    _emit(field, ['onChange'], Offset.zero, {'value': value});
  }

  void submitted(Box field) => _emit(
    _chain(field).where((up) => up.tag == 'form').firstOrNull,
    ['onSubmit'],
    Offset.zero,
  );

  bool focusable(Box box) =>
      !box.disabled &&
      box.id != null &&
      (widgets.contains(box.tag) ||
          box.tag == 'button' ||
          number(box.props['tabIndex'], -1) >= 0 ||
          box.handler('onClick') != null ||
          box.handler('onKeyDown') != null);

  void focused(Box box, {required bool on}) {
    if (on) {
      _focused = box;
      _emit(box, ['onFocus'], Offset.zero);
      if (widgets.contains(box.tag)) _keyboard = true;
    } else if (_focused?.id == box.id) {
      _focused = null;
      _emit(box, ['onBlur'], Offset.zero);
    }
    if (_chain(box).any((up) => up.sensitive & _focus != 0)) restyle();
  }

  static const _keys = {
    'Arrow Left': 'ArrowLeft',
    'Arrow Right': 'ArrowRight',
    'Arrow Up': 'ArrowUp',
    'Arrow Down': 'ArrowDown',
    'Space': ' ',
    'Page Up': 'PageUp',
    'Page Down': 'PageDown',
  };

  KeyEventResult key(Box box, KeyEvent event) {
    final label = event.logicalKey.keyLabel;
    final name = event.logicalKey == LogicalKeyboardKey.space
        ? ' '
        : _keys[label] ??
              (label.length == 1
                  ? event.character ?? label.toLowerCase()
                  : label);
    final names = [if (event is KeyUpEvent) 'onKeyUp' else 'onKeyDown'];
    final listened = _listener(box, names) != null;
    _emit(box, names, Offset.zero, {
      'key': name,
      'repeat': event is KeyRepeatEvent,
    });
    if (widgets.contains(box.tag)) return KeyEventResult.ignored;
    if (event is KeyDownEvent && (name == 'Enter' || name == ' ')) {
      if (_listener(box, ['onClick']) != null || box.tag == 'button') {
        click(box, box.global + box.size.center(Offset.zero));
        return KeyEventResult.handled;
      }
    }
    final typed = name.length == 1 || name.startsWith('Arrow');
    return listened && typed ? KeyEventResult.handled : KeyEventResult.ignored;
  }

  Box? scrollable(Offset at, Offset by) {
    for (final box in _chain(scene.hit(at))) {
      final range = box.scrollRange;
      bool room(double now, double by, double most) =>
          by < 0 ? now > 0.5 : by > 0 && now < most - 0.5;
      final down =
          box.style.scrollsY && room(box.scroll.dy, by.dy, range.height);
      final across =
          box.style.scrollsX && room(box.scroll.dx, by.dx, range.width);
      if (down && by.dy.abs() >= by.dx.abs() || across) return box;
    }
    return null;
  }

  void scroll(Box box, Offset by) {
    final range = box.scrollRange;
    box.scroll = Offset(
      box.style.scrollsX
          ? (box.scroll.dx + by.dx).clamp(0, range.width)
          : box.scroll.dx,
      box.style.scrollsY
          ? (box.scroll.dy + by.dy).clamp(0, range.height)
          : box.scroll.dy,
    );
    box.owner.record = null;
    for (final layer in scene.root!.all.where((inner) => inner.within(box))) {
      layer.owner.record = null;
    }
    scene.painted();
  }

  void wheel(PointerScrollEvent event) {
    final target = scrollable(event.localPosition, event.scrollDelta);
    if (target != null) scroll(target, event.scrollDelta);
    _emit(
      scene.hit(event.localPosition),
      ['onWheel'],
      event.localPosition,
      {'deltaX': event.scrollDelta.dx, 'deltaY': event.scrollDelta.dy},
    );
  }
}
