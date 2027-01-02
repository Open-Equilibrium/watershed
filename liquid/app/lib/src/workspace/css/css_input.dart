import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../app_address.dart' show pressLife;
import 'css_box.dart';
import 'css_control.dart';
import 'css_events.dart';
import 'css_keyboard.dart';
import 'css_keys.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_limits.dart';
import 'css_menus.dart';
import 'css_moments.dart';
import 'css_notes.dart';
import 'css_presses.dart';
import 'css_scene.dart';
import 'css_scroll.dart';
import 'css_selection.dart';
import 'css_svg_shape.dart';
import 'css_touch.dart';
import 'css_value.dart';

const _lastTurn = 32767;
const _hover = 1;
const _active = 2;
const _focus = 4 | 8 | 16;

abstract interface class CssTextControl() {
  bool get offering;
  bool get composing;
  Json get marks;
  bool takes(String key);
  void act(String key, {required bool shift});
  void select(int from, int to);
  void place(Offset at);
  bool scrolls(double by);
  String get words;
  Offset get scrolled;
  Size get range;
  void slide(double? left, double? top);
  void shut();
  void write(String letter);
}

final class CssInput({
  required final Scene scene,
  required final CssEvents events,
  required final CssScroll scrolls,
  required final void Function() restyle,
  required final void Function(String href) visit,
  required final void Function(Box box) pressed,
  required final void Function(Box box) land,
  required final void Function(String notice) refused,
}) {
  this {
    FocusManager.instance.addListener(_refocused);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_touched);
  }

  final texts = <Object, CssTextControl>{};
  final openers = <Object, VoidCallback?>{};
  final note = ValueNotifier<Note?>(null);
  late final moments = CssMoments(this);
  late final inner = CssPresses(this);
  late final touch = CssTouch(this);
  late final selection = CssSelection(this);
  late final menus = CssMenus(this);
  final _nodes = <Object, FocusNode>{};
  var _boxes = <Object, Box>{};
  var _hovered = <Box>[];
  Box? _pressed;
  Offset _pressedAt = .zero;
  Box? _captured;
  Box? _focused;
  Box? _picked;
  int? _pointer;
  var _keyboard = true;
  var _held = false;
  DateTime? _touchedAt;
  VoidCallback? _move;
  var _tabbing = false;
  var _leaving = false;
  final _ignored = <PhysicalKeyboardKey>{};
  final _ahead = <KeyEvent>[];
  var _moving = false;
  MouseCursor cursor = .defer;

  Json get states => {
    'hover': [for (final box in _hovered) ?box.id],
    'active': [for (final box in _chain(_pressed)) ?box.id],
    'focus': _focused?.id,
    'keyboard': _keyboard,
  };

  Box now(Box box) => _boxes[box.token] ?? box;

  bool get used =>
      _held ||
      _nodes.values.any((node) => node.hasPrimaryFocus) ||
      _touchedAt != null && DateTime.now().difference(_touchedAt!) < pressLife;

  FocusNode focusOf(Box box) => _nodes.putIfAbsent(
    box.token,
    () => FocusNode(onKeyEvent: (_, event) => key(now(box), event)),
  );

  void rebind() {
    _boxes = {for (final box in scene.root!.all) box.token: box};
    selection.renew();
    marked();
    scrolls.boxes = _boxes;
    _hovered = [for (final box in _hovered) ?_boxes[box.token]];
    _pressed = _boxes[_pressed?.token];
    _captured = _boxes[_captured?.token];
    if (_focused case final box?
        when box.presses &&
            !_leaving &&
            !_tabbing &&
            !_boxes.containsKey(box.token)) {
      blur(box);
    }
    _focused = _boxes[_focused?.token];
    openers.removeWhere((token, _) => !_boxes.containsKey(token));
    final gone = _nodes.keys.where((token) => !_boxes.containsKey(token));
    if (gone.isEmpty) return;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _nodes.removeWhere((token, node) {
        if (_boxes.containsKey(token) || _built(node)) return false;
        node.dispose();
        return true;
      });
    });
  }

  bool pressedKey(KeyEvent event) {
    _keyboard = event is KeyDownEvent || _keyboard;
    return false;
  }

  void marked() {
    final focused = _focused == null ? null : now(_focused!);
    final next = focused == null || !focused.isMoment
        ? null
        : moments.picked(focused);
    if (identical(next, _picked)) return;
    for (final (box, on) in [(_picked, false), (next, true)]) {
      if (box == null) continue;
      box
        ..picked = on
        ..owner.record = null;
    }
    _picked = next;
    scene.painted();
  }

  void dispose() {
    inner.stop();
    touch.stop();
    menus.stop();
    selection.dispose();
    note.dispose();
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
    _held = now == selection.focus || _nodes.containsValue(now);
    if (!_held) _touchedAt = null;
  }

  bool owns(PointerEvent event) => event.pointer == _pointer;

  void _touched(PointerEvent event) {
    if (event is! PointerDownEvent) return;
    if (!owns(event)) {
      selection.stop();
      _held = false;
      _touchedAt = null;
    }
    _keyboard = false;
  }

  Iterable<Box> _chain(Box? box) => box?.chain ?? const [];

  Json pointAt(Offset at) => {
    ...heldKeys(),
    'clientX': tidy(at.dx / scene.scale),
    'clientY': tidy(at.dy / scene.scale),
  };

  Json pointed(PointerEvent event, [int? button]) => {
    ...pointAt(event.localPosition),
    'pointerId': event.pointer,
    'pointerType': switch (event.kind) {
      .touch => 'touch',
      .stylus || .invertedStylus => 'pen',
      _ => 'mouse',
    },
    'button': ?button,
    'buttons': event.buttons,
  };

  void _emit(String on, Box? box, PointerEvent event, [int? button]) {
    _flushMove();
    events.send([_step(on, box, event, button)]);
  }

  CssStep _step(String on, Box? box, PointerEvent event, [int? button]) =>
      CssStep(on, box, at: event.localPosition, value: pointed(event, button));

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
    final pulls =
        hit?.handle?.contains(scene.toLocal(hit, event.localPosition)) ?? false;
    cursor = pulls
        ? SystemMouseCursors.resizeUpLeftDownRight
        : _cursors[hit?.style.str('cursor')] ?? .defer;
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
    if (touch.pans(event)) return;
    if (_pressed != null && !owns(event)) selection.stop();
    _pointer = event.pointer;
    _touchedAt = .now();
    final hit = scene.hit(event.localPosition);
    if (event.buttons != kPrimaryButton) {
      if (!events.hears(hit, 'onContextMenu')) selection.offer(event.position);
      return menus.down(event);
    }
    _keyboard = false;
    _pressed = hit;
    _pressedAt = event.localPosition;
    _captured = event.kind == .mouse ? null : hit;
    final target = _chain(hit).where(focusable).firstOrNull;
    final touched = event.kind != .mouse;
    if (event.kind == .touch) {
      touch.down(event, hit);
      hover(event);
    }
    void aim() {
      if (target != null &&
          target.choosing == null &&
          !(touched && target.writes)) {
        if (texts[target.token] case final text? when target.writes) {
          text.place(event.position);
        } else {
          focusOf(target).requestFocus();
        }
      } else if (target == null) {
        final modal = scene.modal;
        final focused = _focused;
        if (modal != null) {
          focusOf(modal).requestFocus();
        } else if (focused != null) {
          focusOf(focused).unfocus();
        }
      }
    }

    if (events.hears(hit, 'onMouseDown')) {
      _flushMove();
      events.send(
        [_step('onPointerDown', hit, event, 0)],
        then: ({required refused}) {
          if (!refused) aim();
        },
      );
    } else {
      aim();
      _emit('onPointerDown', hit, event, 0);
    }
    menus.down(event);
    if (hit != null) inner.down(hit, event);
    if (!inner.pulls) selection.down(event, hit, focused: target != null);
    _changed(const [], _chain(hit), _active);
  }

  void capture(Box box) {
    if (_pressed != null) _captured = box;
  }

  void release(Box box) {
    if (_captured?.token == box.token) _captured = null;
  }

  bool pulls(Box box) =>
      events.hears(box, 'onPointerDown') || events.hears(box, 'onPointerMove');

  Box? _under(Offset at) => _captured ?? scene.hit(at) ?? scene.root;

  void move(PointerEvent event) {
    if (touch.pans(event)) return touch.pan(event);
    if (inner.move(event) || selection.move(event)) return;
    if (event.kind != .touch) hover(event);
    _moves(event);
    touch.moved(event);
  }

  void _moves(PointerEvent event) {
    if (!events.hears(_under(event.localPosition), 'onPointerMove')) return;
    _move = () => events.send([
      CssStep(
        'onPointerMove',
        _under(event.localPosition),
        at: event.localPosition,
        value: pointed(event),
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

  (DateTime, Offset, int) _clicked = (DateTime(0), .zero, 0);

  void up(PointerUpEvent event) {
    if (touch.pans(event)) return touch.end(event);
    inner.stop();
    menus.up();
    final pressed = _pressed;
    if (pressed == null) {
      selection.stop();
      _captured = null;
      if (event.kind == .touch) {
        hover(event, left: true);
        touch.stop();
      }
      return;
    }
    final at = event.localPosition;
    _emit('onPointerUp', _under(at), event, 0);
    _pressed = null;
    _captured = null;
    _changed(_chain(pressed), const [], _active);
    if (event.kind == .touch) {
      hover(event, left: true);
      final far = touch.far;
      touch.stop();
      if (far) return selection.stop();
    }
    final now = DateTime.now();
    final (before, place, last) = _clicked;
    final count =
        now.difference(before) < kDoubleTapTimeout &&
            (place - at).distance <
                (event.kind == .touch ? kDoubleTapSlop : kTouchSlop) *
                    scene.scale
        ? last % 3 + 1
        : 1;
    final slid =
        (at - _pressedAt).distance > kTouchSlop * scene.scale &&
        !pulls(pressed);
    if (selection.up(event, count: count) || slid) {
      _clicked = (DateTime(0), at, 0);
      return;
    }
    if (menus.asked) return;
    menus.settle();
    inner.stop();
    final released = _chain(scene.hit(at)).toSet();
    final common = _chain(pressed).where(released.contains).firstOrNull;
    if (common == null) return;
    if (common.writes && focusable(common)) focusOf(common).requestFocus();
    click(common, at, pointed(event, 0));
    inner.up(common);
    if (count == 2) _emit('onDoubleClick', common, event, 0);
    _clicked = (now, at, count);
  }

  void cancel(PointerEvent event) {
    selection.clear();
    inner.stop();
    menus.stop();
    if (event is PointerCancelEvent) touch.stop();
    final pressed = _pressed;
    if (pressed != null) _emit('onPointerCancel', _captured ?? pressed, event);
    if (event.kind == .touch) hover(event, left: true);
    _pressed = null;
    _captured = null;
    _changed(_chain(pressed), const [], _active);
  }

  void click(Box box, Offset at, [Json? value]) {
    pressed(box);
    final details = value ?? pointAt(at);
    final field = labelled(box);
    final href = box.address;
    final since = DateTime.now();
    events.send(
      [CssStep('onClick', box, at: at, value: details)],
      then: field == null && href == null
          ? null
          : ({required refused}) {
              if (refused) return;
              if (field != null) focusOf(now(field)).requestFocus();
              if (href == null) return;
              if (DateTime.now().difference(since) < pressLife) visit(href);
            },
    );
  }

  Box? labelled(Box box) {
    final label = box.chain.where((up) => up.tag == 'label').firstOrNull;
    if (label == null || box.chain.any((up) => up.acts && up.within(label))) {
      return null;
    }
    final target = label.props['htmlFor'];
    return scene.root!.all
        .where(
          (field) =>
              field.acts &&
              (target == null
                  ? field.within(label)
                  : field.props['id'] == target) &&
              focusable(field),
        )
        .firstOrNull;
  }

  Json marks(Box box) => texts[box.token]?.marks ?? const {};

  void press(Box given) {
    final box = now(given);
    final middle = box.global + box.size.center(.zero);
    events.send([CssStep('onClick', box, at: middle, value: heldKeys())]);
  }

  void noted(Box box, String text) =>
      note.value = (token: box.token, text: text);

  int changed(Box field, Json value) {
    note.value = null;
    final box = now(field);
    return events.send([
      CssStep('onInput', box, value: {...value, ...marks(box)}),
    ], reply: true);
  }

  void selected(Box field) =>
      events.later(now(field), 'onSelect', value: () => marks(field));

  void step(Box field, int count) => events.send([
    CssStep('onStep', now(field), value: {'count': count}),
  ], reply: true);

  void submitted(Box field) => events.send([CssStep('onEnter', now(field))]);

  bool focusable(Box box) =>
      !box.inert &&
      box.id != null &&
      box.visible &&
      (box.isField ||
          box.isMoment ||
          box.presses ||
          box.links ||
          box.kind == 'color' ||
          box.isFile ||
          box.kind == 'list' ||
          box.isLayer ||
          box.props['tabIndex'] != null ||
          box.handler('onClick') != null ||
          box.handler('onKeyDown') != null) &&
      scene.open(box) &&
      !box.chain.any(undrawn);

  void focus(Box box) {
    if (used && focusable(box)) focusOf(box).requestFocus();
  }

  void blur(Box box) => _nodes[box.token]?.unfocus();

  void focused(Box given, {required bool on}) {
    final box = now(given);
    if (on) {
      _focused = box;
      if (box.writes || box.isMoment) _keyboard = true;
      events.send([CssStep('onFocus', box)]);
    } else if (_focused?.token == box.token) {
      _focused = null;
      if (note.value?.token == box.token) note.value = null;
      events.send([CssStep('onBlur', box, value: marks(box))]);
    }
    marked();
    if (_chain(box).any((up) => up.sensitive & _focus != 0)) restyle();
  }

  int turnOf(Box box) {
    final turn = number(box.props['tabIndex']).clamp(0, _lastTurn).toInt();
    return (turn == 0 ? _lastTurn + 1 : turn) * (maxNodes + 1) + (box.id ?? 0);
  }

  bool _built(FocusNode node) => node.context?.mounted ?? false;

  void _reach(FocusNode node) =>
      FocusTraversalPolicy.defaultTraversalRequestFocusCallback(node);

  void leave(Box given, {required bool back}) {
    final box = now(given);
    if (_tabbing || !focusOf(box).hasFocus) return;
    final modal = box.layer;
    final id = box.id ?? 0;
    final stops = [
      for (final other in (modal ?? scene.root!).all)
        if (focusable(other) &&
            number(other.props['tabIndex']) >= 0 &&
            !other.isLayer)
          other,
    ];
    final near = back
        ? stops.where((stop) => stop.id! < id).lastOrNull
        : stops.where((stop) => stop.id! > id).firstOrNull;
    stops.sort((one, other) => turnOf(one).compareTo(turnOf(other)));
    final at = stops.indexWhere((stop) => identical(stop.token, box.token));
    final next = at < 0
        ? near
        : (back ? stops.take(at).lastOrNull : stops.elementAtOrNull(at + 1));
    final edge = back ? stops.lastOrNull : stops.firstOrNull;
    final to = next ?? (modal == null ? null : edge ?? modal);
    if (to != null) {
      final node = focusOf(to);
      if (_built(node)) return _reach(node);
      final from = focusOf(box);
      _tabbing = true;
      SchedulerBinding.instance
        ..ensureVisualUpdate()
        ..addPostFrameCallback((_) {
          _tabbing = false;
          final now = FocusManager.instance.primaryFocus;
          final left = now is FocusScopeNode? || identical(now, from);
          if (left && _built(node) && node.canRequestFocus) _reach(node);
          _catchUp();
        });
    } else if (back) {
      focusOf(box).previousFocus();
    } else {
      focusOf(box).nextFocus();
    }
  }

  void after(CssStep step, VoidCallback act, {required bool leaves}) {
    _leaving |= leaves;
    events.send(
      [step],
      then: ({required refused}) {
        if (leaves) _leaving = false;
        if (!refused) act();
        _catchUp();
      },
    );
  }

  void _catchUp() {
    if (_ahead.isEmpty) return;
    FocusManager.instance.applyFocusChangesIfNeeded();
    while (_ahead.isNotEmpty && !_tabbing && !_leaving) {
      final event = _ahead.removeAt(0);
      final box = _focused;
      if (box != null && key(box, event) == .ignored) {
        texts[box.token]?.write(event.character ?? '');
      }
    }
  }

  KeyEventResult key(Box box, KeyEvent event) {
    final pressed = event.physicalKey;
    final {'metaKey': meta, 'ctrlKey': control} = heldKeys();
    final led = meta == true || control == true;
    if (_leaving && !led) {
      _ahead.add(event);
      return .handled;
    }
    if (_tabbing && event is! KeyUpEvent) {
      if (event is KeyDownEvent) _ignored.add(pressed);
      final name = keyName(event);
      if (!led && name.length == 1 && name != ' ') _ahead.add(event);
      return .handled;
    }
    if (_ignored.remove(pressed) && event is KeyUpEvent) return .handled;
    _flushMove();
    return keyed(this, box, event);
  }

  bool wheels(Offset at) => events.hears(scene.hit(at), 'onWheel');

  Box? scrollable(Offset at, Offset by) =>
      scrolls.scrollable(scene.hit(at), by);

  void wheel(PointerEvent event, Offset by, {bool pinch = false}) {
    final at = event.localPosition;
    final value = {
      ...pointed(event),
      'deltaX': tidy(by.dx / scene.scale),
      'deltaY': tidy(by.dy / scene.scale),
      if (pinch) 'ctrlKey': true,
    };
    final step = CssStep('onWheel', scene.hit(at), at: at, value: value);
    events.send(
      [step],
      then: ({required refused}) {
        if (refused || pinch) return;
        if (scrollable(at, by) case final box?) {
          scrolls
            ..by(box, by)
            ..settle(box);
          return;
        }
        if (by.dy != 0) scrolls.page?.pointerScroll(by.dy / scene.scale);
      },
    );
  }
}
