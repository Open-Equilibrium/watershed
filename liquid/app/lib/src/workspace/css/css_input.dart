import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_events.dart';
import 'css_keys.dart';
import 'css_scene.dart';
import 'css_scroll.dart';
import 'css_value.dart';

const _hover = 1;
const _active = 2;
const _writable = {Control.text, Control.area};
const _focus = 4 | 8 | 16;

abstract interface class CssTextControl {
  bool get composing;
  void act(String key, {required bool shift});
}

final class CssInput {
  CssInput({
    required this.scene,
    required this.events,
    required this.scrolls,
    required this.restyle,
  }) {
    FocusManager.instance.addListener(_refocused);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_touched);
  }

  final Scene scene;
  final CssEvents events;
  final CssScroll scrolls;
  final void Function() restyle;
  final texts = <Object, CssTextControl>{};
  final openers = <Object, VoidCallback?>{};
  final _nodes = <Object, FocusNode>{};
  var _boxes = <Object, Box>{};
  var _hovered = <Box>[];
  Box? _pressed;
  Box? _captured;
  Box? _focused;
  int? _pointer;
  var _keyboard = false;
  var _used = false;
  VoidCallback? _move;
  var _moving = false;
  MouseCursor cursor = MouseCursor.defer;

  Json get states => {
    'hover': [for (final box in _hovered) ?box.id],
    'active': [for (final box in _chain(_pressed)) ?box.id],
    'focus': _focused?.id,
    'keyboard': _keyboard,
  };

  Box now(Box box) => _boxes[box.token] ?? box;

  bool get used => _used;

  FocusNode focusOf(Box box) => _nodes.putIfAbsent(
    box.token,
    () => FocusNode(onKeyEvent: (_, event) => key(now(box), event)),
  );

  void rebind() {
    _boxes = {for (final box in scene.root!.all) box.token: box};
    scrolls.boxes = _boxes;
    _hovered = [for (final box in _hovered) ?_boxes[box.token]];
    _pressed = _boxes[_pressed?.token];
    _captured = _boxes[_captured?.token];
    _focused = _boxes[_focused?.token];
    openers.removeWhere((token, _) => !_boxes.containsKey(token));
    final gone = _nodes.keys.where((token) => !_boxes.containsKey(token));
    if (gone.isEmpty) return;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _nodes.removeWhere((token, node) {
        if (_boxes.containsKey(token) || node.context != null) return false;
        node.dispose();
        return true;
      });
    });
  }

  bool keyed(KeyEvent event) {
    _keyboard = event is KeyDownEvent || _keyboard;
    return false;
  }

  void dispose() {
    _move = null;
    FocusManager.instance.removeListener(_refocused);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_touched);
    for (final node in _nodes.values) {
      node.dispose();
    }
  }

  void _refocused() {
    final now = FocusManager.instance.primaryFocus;
    if (now == null || now is FocusScopeNode) return;
    _used = _nodes.containsValue(now);
  }

  void _touched(PointerEvent event) {
    if (event is PointerDownEvent) _used = event.pointer == _pointer;
  }

  Iterable<Box> _chain(Box? box) sync* {
    for (var up = box; up != null; up = up.parent) {
      yield up;
    }
  }

  Json _client(Offset at) => {
    'clientX': tidy(at.dx / scene.scale),
    'clientY': tidy(at.dy / scene.scale),
  };

  Json _pointed(PointerEvent event, [int? button]) => {
    ...heldKeys(),
    ..._client(event.localPosition),
    'pointerId': event.pointer,
    'pointerType': switch (event.kind) {
      PointerDeviceKind.touch => 'touch',
      PointerDeviceKind.stylus || PointerDeviceKind.invertedStylus => 'pen',
      _ => 'mouse',
    },
    'button': ?button,
    'buttons': event.buttons,
  };

  void _emit(String on, Box? box, PointerEvent event, [int? button]) {
    _flushMove();
    events.send([
      CssStep(on, box, at: event.localPosition, value: _pointed(event, button)),
    ]);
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

  void hover(PointerEvent event, {bool left = false}) {
    final hit = left ? null : scene.hit(event.localPosition);
    cursor = _cursors[hit?.style.str('cursor')] ?? MouseCursor.defer;
    final next = _chain(hit).toList();
    if (next.length == _hovered.length &&
        (next.isEmpty || identical(next.first, _hovered.first))) {
      return;
    }
    final before = _hovered;
    _hovered = next;
    for (final box in before.where((box) => !next.contains(box))) {
      _emit('onPointerLeave', box, event);
    }
    for (final box in next.reversed.where((box) => !before.contains(box))) {
      _emit('onPointerEnter', box, event);
    }
    _changed(before, next, _hover);
  }

  void _touch(Iterable<Box> boxes) {
    for (final box in boxes.where((box) => controlOf(box) != null)) {
      final down = _chain(_pressed).contains(box);
      final touch = !_hovered.contains(box) ? 0 : (down ? _active : _hover);
      if (touch == box.touch) continue;
      box
        ..touch = touch
        ..owner.record = null;
      scene.painted();
    }
  }

  void _changed(Iterable<Box> before, Iterable<Box> next, int state) {
    _touch({...before, ...next});
    Set<int?> ids(Iterable<Box> boxes) => {
      for (final box in boxes)
        if (box.sensitive & state != 0) box.id,
    };
    if (!setEquals(ids(before), ids(next))) restyle();
  }

  void down(PointerDownEvent event) {
    _pointer = event.pointer;
    _used = true;
    if (event.buttons != kPrimaryButton) return;
    _keyboard = false;
    final hit = scene.hit(event.localPosition);
    _pressed = hit;
    _captured = event.kind == PointerDeviceKind.mouse ? null : hit;
    final target = _chain(hit).where(focusable).firstOrNull;
    final mouse = event.kind == PointerDeviceKind.mouse;
    if (target != null && (mouse || target.ticks || !target.isWidget)) {
      focusOf(target).requestFocus();
    } else if (target == null && _focused != null) {
      focusOf(_focused!).unfocus();
    }
    _emit('onPointerDown', hit, event, 0);
    _changed(const [], _chain(hit), _active);
  }

  void capture(Box box) {
    if (_pressed != null) _captured = box;
  }

  void release(Box box) {
    if (_captured?.token == box.token) _captured = null;
  }

  Box? _under(Offset at) => _captured ?? scene.hit(at) ?? scene.root;

  void move(PointerEvent event) {
    hover(event);
    if (!events.hears(_under(event.localPosition), 'onPointerMove')) return;
    _move = () => events.send([
      CssStep(
        'onPointerMove',
        _under(event.localPosition),
        at: event.localPosition,
        value: _pointed(event),
      ),
    ]);
    if (_moving) return;
    _moving = true;
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      _moving = false;
      _flushMove();
    });
  }

  void _flushMove() {
    final move = _move;
    _move = null;
    move?.call();
  }

  (DateTime, Offset) _clicked = (DateTime(0), Offset.zero);

  void up(PointerUpEvent event) {
    final pressed = _pressed;
    if (pressed == null) return;
    final at = event.localPosition;
    _emit('onPointerUp', _under(at), event, 0);
    _pressed = null;
    _captured = null;
    _changed(_chain(pressed), const [], _active);
    final released = _chain(scene.hit(at)).toSet();
    final common = _chain(pressed).where(released.contains).firstOrNull;
    if (common == null) return;
    click(common, at, _pointed(event, 0));
    final now = DateTime.now();
    final (before, place) = _clicked;
    final twice =
        now.difference(before) < kDoubleTapTimeout &&
        (place - at).distance < kDoubleTapSlop * scene.scale;
    if (twice) _emit('onDoubleClick', common, event, 0);
    _clicked = (twice ? DateTime(0) : now, at);
  }

  void cancel() {
    final pressed = _pressed;
    _pressed = null;
    _captured = null;
    _changed(_chain(pressed), const [], _active);
  }

  Box? _form(Box box) =>
      _chain(box).where((up) => up.tag == 'form').firstOrNull;

  void click(Box box, Offset at, [Json? value]) {
    final details = value ?? {...heldKeys(), ..._client(at)};
    final clicked = CssStep('onClick', box, at: at, value: details);
    final label = _chain(box).where((up) => up.tag == 'label').firstOrNull;
    if (box.ticks) {
      events.send(_ticked(box, clicked));
      return;
    }
    final field = label == null || box.isWidget ? null : _field(label);
    if (field != null && field.ticks) {
      events.send([clicked, ..._ticked(field)]);
      return;
    }
    if (field != null) focusOf(field).requestFocus();
    events.send([clicked, ?_submit(box, at)]);
  }

  CssStep? _submit(Box box, Offset at) {
    final button = _chain(box).where((up) => up.tag == 'button').firstOrNull;
    if (button == null || button.disabled) return null;
    if (button.props['type'] == 'button') return null;
    return CssStep('onSubmit', _form(button), at: at);
  }

  Box? _field(Box label) {
    final target = label.props['htmlFor'];
    return scene.widgetBoxes
        .where(
          (field) => target == null
              ? field.within(label)
              : field.props['id'] == target,
        )
        .firstOrNull;
  }

  List<CssStep> _ticked(Box field, [CssStep? clicked]) {
    final on = field.props['checked'] == true;
    final radio = field.props['type'] == 'radio';
    final value = {
      ...clicked?.value ?? heldKeys(),
      'checked': radio || !on,
      'value': field.props['value'],
    };
    return [
      CssStep('onClick', field, at: clicked?.at, value: value),
      if (!radio || !on) ...[
        CssStep('onInput', field, value: value),
        CssStep('onChange', field, value: value),
      ],
    ];
  }

  void toggle(Box field) => events.send(_ticked(now(field)));

  int changed(Box field, String value) {
    final box = now(field);
    return events.send([
      CssStep('onInput', box, value: {'value': value}),
      CssStep('onChange', box, value: {'value': value}),
    ], reply: box.props['value'] != null);
  }

  void submitted(Box field) =>
      events.send([CssStep('onSubmit', _form(now(field)))]);

  bool focusable(Box box) =>
      !box.disabled &&
      box.id != null &&
      (widgets.contains(box.tag) ||
          box.tag == 'button' ||
          box.props['tabIndex'] != null ||
          box.handler('onClick') != null ||
          box.handler('onKeyDown') != null);

  void focus(Box box) {
    if (_used && focusable(box)) focusOf(box).requestFocus();
  }

  void blur(Box box) => _nodes[box.token]?.unfocus();

  void focused(Box given, {required bool on}) {
    final box = now(given);
    if (on) {
      _focused = box;
      if (_writable.contains(controlOf(box))) _keyboard = true;
      events.send([CssStep('onFocus', box)]);
    } else if (_focused?.token == box.token) {
      _focused = null;
      events.send([CssStep('onBlur', box)]);
    }
    if (_chain(box).any((up) => up.sensitive & _focus != 0)) restyle();
  }

  KeyEventResult key(Box box, KeyEvent event) {
    _flushMove();
    final up = event is KeyUpEvent;
    final on = up ? 'onKeyUp' : 'onKeyDown';
    final name = keyName(event);
    final value = {
      ...heldKeys(),
      'key': name,
      'code': keyCode(event),
      'repeat': event is KeyRepeatEvent,
    };
    if (texts[box.token] case final text?) {
      return _typed(box, text, CssStep(on, box, value: value), name);
    }
    final pressed = CssStep(on, box, value: value);
    final presses =
        event is KeyDownEvent &&
        (name == ' ' || name == 'Enter' && !box.ticks) &&
        (box.ticks || !widgets.contains(box.tag));
    final middle = box.global + box.size.center(Offset.zero);
    final heard = events.hears(box, on);
    if (presses && box.ticks) {
      events.send([pressed, ..._ticked(box)]);
      return KeyEventResult.handled;
    }
    if (presses && (events.hears(box, 'onClick') || box.tag == 'button')) {
      events.send([
        pressed,
        CssStep('onClick', box, at: middle, value: heldKeys()),
        ?_submit(box, middle),
      ]);
      return KeyEventResult.handled;
    }
    if (name == 'Tab' && heard && !up) {
      final back = HardwareKeyboard.instance.isShiftPressed;
      events.send(
        [pressed],
        then: ({required refused}) {
          if (!refused) leave(box, back: back);
        },
      );
      return KeyEventResult.handled;
    }
    if (box.tag == 'select' &&
        event is KeyDownEvent &&
        (name == ' ' || name == 'Enter' || name == 'ArrowDown')) {
      events.send(
        [pressed],
        then: ({required refused}) {
          if (!refused) openers[box.token]?.call();
        },
      );
      return KeyEventResult.handled;
    }
    events.send([pressed]);
    if (widgets.contains(box.tag)) return KeyEventResult.ignored;
    final typed = name.length == 1 || name.startsWith('Arrow');
    return heard && typed ? KeyEventResult.handled : KeyEventResult.ignored;
  }

  void leave(Box box, {required bool back}) {
    final node = focusOf(box);
    if (back) {
      node.previousFocus();
    } else {
      node.nextFocus();
    }
  }

  KeyEventResult _typed(
    Box box,
    CssTextControl text,
    CssStep step,
    String name,
  ) {
    final long = box.tag == 'textarea';
    final refusable =
        name == 'Enter' ||
        name == 'Tab' ||
        name == 'Escape' ||
        !long && (name == 'ArrowUp' || name == 'ArrowDown');
    if (!events.hears(box, step.on)) return KeyEventResult.ignored;
    if (text.composing) return KeyEventResult.ignored;
    if (step.on == 'onKeyUp' || !refusable) {
      final value = {...step.value, 'fixed': step.on == 'onKeyDown'};
      events.send([CssStep(step.on, box, value: value)]);
      return KeyEventResult.ignored;
    }
    final shift = HardwareKeyboard.instance.isShiftPressed;
    events.send(
      [step],
      then: ({required refused}) {
        if (!refused) text.act(name, shift: shift);
      },
    );
    return KeyEventResult.handled;
  }

  bool wheels(Offset at) => events.hears(scene.hit(at), 'onWheel');

  Box? scrollable(Offset at, Offset by) =>
      scrolls.scrollable(scene.hit(at), by);

  void wheel(PointerEvent event, Offset by) {
    final at = event.localPosition;
    final value = {
      ..._pointed(event),
      'deltaX': tidy(by.dx / scene.scale),
      'deltaY': tidy(by.dy / scene.scale),
    };
    final step = CssStep('onWheel', scene.hit(at), at: at, value: value);
    events.send(
      [step],
      then: ({required refused}) {
        if (refused) return;
        if (scrollable(at, by) case final box?) return scrolls.by(box, by);
        if (by.dy != 0) scrolls.page?.pointerScroll(by.dy / scene.scale);
      },
    );
  }
}
