import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../../theme/theme.dart';
import '../app_kit.dart';
import '../app_view.dart';
import 'css_assets.dart';
import 'css_box.dart';
import 'css_canvas.dart';
import 'css_fields.dart';
import 'css_scene.dart';
import 'css_value.dart';

const _hover = 1;
const _active = 2;
const _focus = 4 | 8 | 16;

class CssView extends StatefulWidget {
  const CssView({super.key, required this.app});

  final AppView app;

  static bool shows(Map<String, Object?> tree) => tree['css'] != null;

  @override
  State<CssView> createState() => CssViewState();
}

class CssViewState extends State<CssView> with SingleTickerProviderStateMixin {
  late final _assets = CssAssets(widget.app.files, _assetsChanged);
  late final scene = Scene(fonts: _assets.fonts, images: _assets.image);
  late final Ticker _ticker = createTicker(_tick);
  final _nodes = <int, FocusNode>{};
  final _timers = <int, (int, Timer)>{};
  final _handlers = <int, int>{};
  final _ids = <Json, String>{};
  Json? _tree;
  Json _around = const {};
  double _width = 0;
  Duration? _last;
  var _hovered = <Box>[];
  Box? _pressed;
  Box? _captured;
  Box? _focused;
  var _keyboard = false;
  var _awaiting = false;
  var _restyleAgain = false;
  var _framing = false;
  var _turn = 0;
  int _asked = 0;
  var _shown = false;
  var _visible = true;
  final _pendingFrames = <int>{};
  ScrollPosition? _page;
  (int, Object?)? _move;
  var _moving = false;

  int frames = 0;

  @override
  void initState() {
    super.initState();
    widget.app
      ..onFrame = _framed
      ..addListener(_arrived);
    HardwareKeyboard.instance.addHandler(_keyed);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final page = Scrollable.maybeOf(context)?.position;
    if (page != _page) {
      _page?.removeListener(_look);
      _page = page?..addListener(_look);
    }
    final media = MediaQuery.of(context);
    final ws = context.ws;
    final height = page != null && page.hasViewportDimension
        ? page.viewportDimension
        : media.size.height;
    _around = {
      'height': height,
      'dark': Theme.of(context).brightness == Brightness.dark,
      'reduced': media.disableAnimations,
      'theme': {
        for (final (name, colour) in [
          ('accent', ws.accent),
          ('text', ws.text),
          ('text-muted', ws.textMuted),
          ('background', ws.card),
          ('surface', ws.surface),
          ('border', ws.border),
          ('success', ws.success),
          ('warning', ws.warning),
          ('danger', ws.danger),
          ('data1', ws.data1),
          ('data2', ws.data2),
          ('data3', ws.data3),
        ])
          name: hexOf(colour),
      },
    };
    scene.still = media.disableAnimations;
    if (_width > 0) _restyle();
  }

  @override
  void dispose() {
    widget.app
      ..onFrame = null
      ..removeListener(_arrived);
    HardwareKeyboard.instance.removeHandler(_keyed);
    _page?.removeListener(_look);
    _ticker.dispose();
    for (final (_, timer) in _timers.values) {
      timer.cancel();
    }
    for (final node in _nodes.values) {
      node.dispose();
    }
    _assets.dispose();
    scene.dispose();
    super.dispose();
  }

  bool _keyed(KeyEvent event) {
    _keyboard = event is KeyDownEvent || _keyboard;
    return false;
  }

  void _assetsChanged() {
    if (!mounted) return;
    scene.forget();
  }

  String _key(Json style) => _ids[style] ??= jsonEncode(style);

  Json get _css => _tree!['css']! as Json;

  void _arrived() {
    final tree = widget.app.tree;
    if (tree == null || identical(tree, _tree) || !CssView.shows(tree)) return;
    _tree = tree;
    final css = _css;
    if (css['turn'] == _asked) _awaiting = false;
    _framing = false;
    if (_restyleAgain && !_awaiting) _restyle();
    if (!_shown) {
      if (css['turn'] == null) return;
      _shown = true;
    }
    _assets.declare(css['fonts']! as List);
    scene.fonts = _assets.fonts;
    _ids.clear();
    scene.update(tree, _key);
    _rebind();
    _retime();
    for (final box in scene.canvases) {
      _pendingFrames.add(box.canvas!);
    }
    _look();
    _pump();
    if (mounted) setState(() {});
  }

  void _rebind() {
    final byId = {for (final box in scene.root!.all) ?box.id: box};
    _hovered = [for (final box in _hovered) ?byId[box.id]];
    _pressed = byId[_pressed?.id];
    _captured = byId[_captured?.id];
    _focused = byId[_focused?.id];
  }

  void _restyle() {
    if (_awaiting) {
      _restyleAgain = true;
      return;
    }
    _restyleAgain = false;
    _awaiting = true;
    _asked = ++_turn;
    widget.app.send(0, {
      'op': 'style',
      'turn': _asked,
      'version': _tree == null ? 0 : _css['version'],
      'around': {
        ..._around,
        'width': _width,
        'hover': [for (final box in _hovered) ?box.id],
        'active': [for (final box in _chain(_pressed)) ?box.id],
        'focus': _focused?.id,
        'keyboard': _keyboard,
      },
    });
  }

  void restyleNow() => _restyle();

  void refresh() => setState(() {});

  Offset toScreen(Offset at) =>
      (context.findRenderObject()! as RenderBox).localToGlobal(at);

  void sized(double width) {
    if (width == _width) return;
    _width = width;
    scheduleMicrotask(() {
      if (mounted) _restyle();
    });
  }

  void _retime() {
    final wanted = _visible ? (_css['timers'] as List?) ?? const [] : const [];
    for (final index in _timers.keys.toList()) {
      if (index >= wanted.length ||
          (wanted[index] as List)[1] != _timers[index]!.$1) {
        _timers.remove(index)!.$2.cancel();
      }
    }
    for (final (index, raw) in wanted.indexed) {
      final [handler as int, ms as num] = raw as List;
      _handlers[index] = handler;
      _timers[index] ??= (
        ms.round(),
        Timer.periodic(Duration(milliseconds: ms.round()), (_) {
          widget.app.send(_handlers[index]!, null);
        }),
      );
    }
  }

  void _look() {
    if (!mounted || scene.root == null) return;
    final box = context.findRenderObject();
    var visible = true;
    if (box is RenderBox && box.hasSize && box.attached && _page != null) {
      final viewport = RenderAbstractViewport.maybeOf(box) as RenderBox?;
      if (viewport != null) {
        final rect = MatrixUtils.transformRect(
          box.getTransformTo(viewport),
          Offset.zero & box.size,
        );
        visible = rect.overlaps(Offset.zero & viewport.size);
      }
    }
    if (visible != _visible) {
      _visible = visible;
      _retime();
    }
    _run();
  }

  bool get _animated =>
      scene.canvases.any((box) => box.props['animate'] == true);

  void _run() {
    final run = _visible && (scene.moving || _animated);
    if (run && !_ticker.isActive) {
      _last = null;
      unawaited(_ticker.start());
    } else if (!run && _ticker.isActive) {
      _ticker.stop();
    }
  }

  void _tick(Duration elapsed) {
    final passed = _last == null
        ? 0.0
        : (elapsed - _last!).inMicroseconds / Duration.microsecondsPerSecond;
    _last = elapsed;
    scene.step(scene.now + math.min(passed, 0.25));
    if (_animated) {
      for (final box in scene.canvases) {
        if (box.props['animate'] == true) _pendingFrames.add(box.canvas!);
      }
      _pump();
    }
    if (!scene.moving && !_animated) _ticker.stop();
  }

  final _drawnAt = <int, double>{};

  void _pump() {
    if (_framing || _pendingFrames.isEmpty) return;
    if (scene.relayout) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) _pump();
      });
      return;
    }
    final index = _pendingFrames.first;
    _pendingFrames.remove(index);
    final box = scene.canvases.where((box) => box.canvas == index).firstOrNull;
    if (box == null) return _pump();
    _framing = true;
    final before = _drawnAt[index] ?? scene.now;
    _drawnAt[index] = scene.now;
    _turn++;
    widget.app.send(0, {
      'op': 'frame',
      'turn': -_turn,
      'canvas': index,
      'frame': {
        'time': scene.now,
        'dt': scene.now - before,
        'width': box.contentRect.width,
        'height': box.contentRect.height,
        'reduced': scene.still,
      },
    });
  }

  void _framed(Json frame) {
    _framing = false;
    frames++;
    final box = scene.canvases
        .where((box) => box.canvas == frame['canvas'])
        .firstOrNull;
    if (box != null) {
      box.drawing = replay(
        frame['draw']! as List<Object?>,
        box.contentRect.size,
        scene.fonts,
        _assets.image,
      );
      box.owner.entries = null;
      scene.painted();
    }
    if (_pendingFrames.isNotEmpty) _pump();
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
    final local = scene.localTo(box, at);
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
      widget.app.send(handler, {..._details(held, at), ...extra});
    }
  }

  MouseCursor cursor = MouseCursor.defer;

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
        widget.app.send(handler, _details(box, at ?? Offset.zero));
      }
    }
    for (final box in next.where((box) => !before.contains(box))) {
      if (box.handler('onPointerEnter') case final handler?) {
        widget.app.send(handler, _details(box, at!));
      }
    }
    _changed(before, next, _hover);
  }

  void _changed(Iterable<Box> before, Iterable<Box> next, int state) {
    Set<int?> ids(Iterable<Box> boxes) => {
      for (final box in boxes)
        if (box.sensitive & state != 0) box.id,
    };
    if (!setEquals(ids(before), ids(next))) _restyle();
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
    final focusable = _chain(hit).where(_focusable).firstOrNull;
    if (focusable != null && !widgets.contains(focusable.tag)) {
      _nodes[focusable.id]?.requestFocus();
    } else if (focusable == null) {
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
      if (_move case (final handler, final value) when mounted) {
        widget.app.send(handler, value);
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
    if (field.props['type'] == 'checkbox' || field.props['type'] == 'radio') {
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

  bool _focusable(Box box) =>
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
    if (_chain(box).any((up) => up.sensitive & _focus != 0)) _restyle();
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
    box.owner.entries = null;
    for (final layer in scene.root!.all.where((inner) => inner.within(box))) {
      layer.owner.entries = null;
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

  String _label(Box box) {
    for (final name in ['aria-label', 'alt', 'title', 'placeholder']) {
      if (box.props[name] case final String label) return label;
    }
    return _words(box);
  }

  String _words(Box box) {
    if (box.isText) {
      return [
        for (final piece in box.pieces!)
          piece.atomic ? _words(piece.box!) : piece.text,
      ].join().trim();
    }
    return [
      for (final child in box.children)
        if (!child.shape && child.props['aria-hidden'] == null) _words(child),
    ].where((part) => part.isNotEmpty).join(' ');
  }

  static bool _hidden(Box box) {
    for (Box? up = box; up != null; up = up.parent) {
      final hidden = up.props['aria-hidden'];
      if (hidden == true || hidden == 'true' || !up.style.visible) return true;
    }
    return false;
  }

  static bool _region(Box box) =>
      box.tag != 'button' && box.handler('onClick') == null;

  final _order = Map<Box, int>.identity();

  Widget _inOrder(Box box, Widget child) => Semantics(
    sortKey: OrdinalSortKey((_order[box] ?? 0).toDouble()),
    child: child,
  );

  List<Widget> _spoken() {
    final parts = <Widget>[];
    void say(Box box, Widget words) => parts.add(
      _Placed(
        key: ValueKey(('said', parts.length)),
        box: box,
        child: _inOrder(box, words),
      ),
    );
    bool acts(Box box) =>
        widgets.contains(box.tag) ||
        box.kit != null ||
        _focusable(box) && !_region(box);
    void visit(Box box) {
      if (_hidden(box)) return;
      final named = box.props['aria-label'] ?? box.props['alt'];
      if (_focusable(box) && _region(box)) {
        box.children.forEach(visit);
        return;
      }
      if (acts(box)) return;
      final pictured = const {
        'img',
        'svg',
        'canvas',
        'progress',
        'meter',
      }.contains(box.tag);
      if (pictured || named != null && box.id != null) {
        if (named != null) {
          say(
            box,
            Semantics(
              image: pictured,
              container: true,
              label: '$named',
              value: box.tag == 'progress' ? '${box.props['value']}' : null,
            ),
          );
        }
        if (pictured || box.props['role'] == 'img') return;
      }
      if (box.isText) {
        final heading = RegExp(r'^h[1-6]$').hasMatch(box.parent!.tag);
        final live = box.parent!.props['aria-live'] != null;
        final plain = [
          for (final piece in box.pieces!)
            if (piece.box case final inner? when piece.atomic)
              inner.all.any(acts) ? ' ' : _words(inner)
            else
              piece.text,
        ].join().trim();
        if (plain.isNotEmpty) {
          say(
            box,
            Semantics(
              container: true,
              header: heading,
              liveRegion: live,
              label: plain,
            ),
          );
        }
        box.children.where((child) => child.all.any(acts)).forEach(visit);
        return;
      }
      box.children.forEach(visit);
    }

    visit(scene.root!);
    return parts;
  }

  Widget _focusTarget(Box box) {
    final region = _region(box);
    final name = region
        ? '${box.props['aria-label'] ?? box.props['title'] ?? ''}'
        : _label(box);
    final silent = region && name.isEmpty;
    final focus = Focus(
      focusNode: _nodes.putIfAbsent(box.id!, FocusNode.new),
      skipTraversal: number(box.props['tabIndex']) < 0,
      includeSemantics: !silent,
      onFocusChange: (on) => focused(box, on: on),
      onKeyEvent: (_, event) => key(box, event),
      child: const SizedBox.expand(),
    );
    return _Placed(
      key: ValueKey(('focus', box.id)),
      box: box,
      child: silent
          ? focus
          : Semantics(
              container: true,
              sortKey: OrdinalSortKey((_order[box] ?? 0).toDouble()),
              button: !region,
              enabled: region ? null : !box.disabled,
              label: name,
              onTap: region
                  ? null
                  : () => click(box, box.global + box.size.center(Offset.zero)),
              child: focus,
            ),
    );
  }

  List<Widget> _children() {
    final all = scene.root!.all.toList();
    final semantics = SemanticsBinding.instance.semanticsEnabled;
    _order
      ..clear()
      ..addEntries([
        for (final (index, box) in all.indexed) MapEntry(box, index),
      ]);
    return [
      for (final box in scene.widgetBoxes)
        _Placed(
          key: ValueKey(('widget', box.id)),
          box: box,
          content: true,
          child: _inOrder(
            box,
            box.kit != null && box.tag != 'select'
                ? AppKit(node: box.kit!, send: widget.app.send)
                : CssField(
                    box: box,
                    view: this,
                    focus: _nodes.putIfAbsent(box.id!, FocusNode.new),
                  ),
          ),
        ),
      for (final box in all)
        if (_focusable(box) && !widgets.contains(box.tag) && box.kit == null)
          _focusTarget(box),
      if (semantics) ..._spoken(),
    ];
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        sized(constraints.maxWidth);
        if (scene.root == null) return const SizedBox(height: 40);
        return DefaultTextStyle(
          style: const TextStyle(),
          child: _SceneWidget(state: this, children: _children()),
        );
      },
    );
  }
}

class _Data extends ContainerBoxParentData<RenderBox> {
  Box? box;
  bool content = false;
}

class _Placed extends ParentDataWidget<_Data> {
  const _Placed({
    super.key,
    required this.box,
    required super.child,
    this.content = false,
  });

  final Box box;
  final bool content;

  @override
  void applyParentData(RenderObject renderObject) {
    final data = renderObject.parentData! as _Data;
    if (identical(data.box, box) && data.content == content) return;
    data
      ..box = box
      ..content = content;
    renderObject.parent?.markNeedsLayout();
  }

  @override
  Type get debugTypicalAncestorWidgetClass => _SceneWidget;
}

class _SceneWidget extends MultiChildRenderObjectWidget {
  const _SceneWidget({required this.state, required super.children});

  final CssViewState state;

  @override
  RenderScene createRenderObject(BuildContext context) => RenderScene(state);

  @override
  void updateRenderObject(BuildContext context, RenderScene renderObject) {
    renderObject.markNeedsLayout();
  }
}

class RenderScene extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _Data>,
        RenderBoxContainerDefaultsMixin<RenderBox, _Data>
    implements MouseTrackerAnnotation {
  RenderScene(this.state);

  final CssViewState state;
  late final _pan =
      PanGestureRecognizer(supportedDevices: {PointerDeviceKind.trackpad})
        ..onUpdate = (details) {
          if (_scrolled case final box?) state.scroll(box, -details.delta);
        }
        ..onEnd = (details) => _fling(-details.velocity.pixelsPerSecond);
  final _eager = EagerGestureRecognizer();
  Box? _scrolled;
  double _composited = 0;

  Scene get scene => state.scene;

  void _fling(Offset speed) {
    final box = _scrolled;
    if (box == null || speed.distance < 50) return;
    final (x, y) = (
      FrictionSimulation(0.135, 0, speed.dx),
      FrictionSimulation(0.135, 0, speed.dy),
    );
    var before = Offset.zero;
    late final Ticker ticker;
    ticker = Ticker((elapsed) {
      final time = elapsed.inMicroseconds / 1e6;
      final at = Offset(x.x(time), y.x(time));
      if (!attached || x.isDone(time) && y.isDone(time) || time > 3) {
        ticker
          ..stop()
          ..dispose();
        return;
      }
      state.scroll(box, at - before);
      before = at;
    });
    unawaited(ticker.start());
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    scene.addListener(_changed);
  }

  @override
  void detach() {
    scene.removeListener(_changed);
    super.detach();
  }

  final _clip = LayerHandle<ClipRectLayer>();

  @override
  void dispose() {
    _clip.layer = null;
    _pan.dispose();
    _eager.dispose();
    super.dispose();
  }

  void _changed() {
    if (scene.relayout) markNeedsLayout();
    markNeedsPaint();
    final heavy = scene.heavy ? 1.0 : 0.0;
    if (heavy != _composited) {
      _composited = heavy;
      markNeedsCompositingBitsUpdate();
    }
  }

  @override
  bool get alwaysNeedsCompositing => scene.heavy;

  @override
  bool get isRepaintBoundary => true;

  @override
  void setupParentData(RenderObject child) {
    if (child.parentData is! _Data) child.parentData = _Data();
  }

  @override
  void performLayout() {
    for (final child in getChildrenAsList()) {
      final data = child.parentData! as _Data;
      if (!data.content) continue;
      data.box!.child = child;
      if (!scene.relayout) data.box!.layout?.dirty(data.box!);
    }
    scene.measureWidget = (box, room) {
      final child = box.child;
      if (child == null) return Size(room, 24);
      child.layout(BoxConstraints(maxWidth: room), parentUsesSize: true);
      return child.size;
    };
    final whole = scene.layout(constraints.maxWidth);
    size = constraints.constrain(whole);
    for (final child in getChildrenAsList()) {
      final data = child.parentData! as _Data;
      final box = data.box!;
      child.layout(
        BoxConstraints.tight(data.content ? box.contentRect.size : box.size),
        parentUsesSize: data.content,
      );
      data.offset =
          box.global + (data.content ? box.contentRect.topLeft : Offset.zero);
    }
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    _clip.layer = context.pushClipRect(
      needsCompositing,
      offset,
      Offset.zero & size,
      scene.paint,
      oldLayer: _clip.layer,
    );
  }

  @override
  bool hitTestSelf(Offset position) => true;

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    final box = scene.hit(position);
    final child = box?.child;
    if (box == null || child == null) return false;
    final local = scene.localTo(box, position) - box.contentRect.topLeft;
    return result.addWithPaintOffset(
      offset: position - local,
      position: position,
      hitTest: (result, _) => child.hitTest(result, position: local),
    );
  }

  @override
  void handleEvent(PointerEvent event, HitTestEntry entry) {
    switch (event) {
      case PointerDownEvent():
        _eager.addPointer(event);
        state.down(event);
      case PointerHoverEvent() || PointerMoveEvent():
        state.move(event);
      case PointerUpEvent():
        state.up(event);
      case PointerCancelEvent():
        state.cancel();
      case PointerScrollEvent():
        if (state.scrollable(event.localPosition, event.scrollDelta) != null) {
          GestureBinding.instance.pointerSignalResolver.register(
            event,
            (event) => state.wheel(
              (event as PointerScrollEvent).transformed(entry.transform),
            ),
          );
        }
      case PointerPanZoomStartEvent():
        _scrolled =
            state.scrollable(event.localPosition, const Offset(0, 1)) ??
            state.scrollable(event.localPosition, const Offset(0, -1)) ??
            state.scrollable(event.localPosition, const Offset(1, 0)) ??
            state.scrollable(event.localPosition, const Offset(-1, 0));
        if (_scrolled != null) _pan.addPointerPanZoom(event);
    }
  }

  @override
  MouseCursor get cursor => state.cursor;

  @override
  PointerEnterEventListener? get onEnter => null;

  @override
  PointerExitEventListener? get onExit =>
      (_) => state.hover(null);

  @override
  bool get validForMouseTracker => attached;
}
