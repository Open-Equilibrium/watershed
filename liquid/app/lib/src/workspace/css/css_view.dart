import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../../theme/theme.dart';
import '../app_view.dart';
import 'css_assets.dart';
import 'css_canvas.dart';
import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_input.dart';
import 'css_limits.dart';
import 'css_parts.dart';
import 'css_render.dart';
import 'css_scene.dart';
import 'css_value.dart';

class CssView extends StatefulWidget {
  const CssView({super.key, required this.app, this.height});

  final AppView app;
  final double? height;

  static bool shows(Map<String, Object?> tree) => tree['css'] != null;

  @override
  State<CssView> createState() => CssViewState();
}

class CssViewState extends State<CssView> with SingleTickerProviderStateMixin {
  late final _assets = CssAssets(widget.app, _loaded);
  late final scene = Scene(AppInk(fonts: CssFonts(), images: _assets.image));
  late final _input = CssInput(
    scene: scene,
    send: widget.app.send,
    restyle: _restyle,
  );
  late final _parts = SceneParts(scene, _input);
  late final Ticker _ticker = createTicker((elapsed) {
    _guarded(() => _tick(elapsed));
  });
  final _timers = <int, (int, Timer)>{};
  final _handlers = <int, int>{};
  Json? _tree;
  Json _around = const {};
  double _width = 0;
  double _window = 0;
  double _height = 0;
  Duration? _last;
  var _awaiting = false;
  var _restyleAgain = false;
  var _framing = false;
  var _broken = false;
  var _turn = 0;
  int _asked = 0;
  var _shown = false;
  var _visible = true;
  final _pendingFrames = <int>{};
  final _drawnAt = <int, double>{};
  ScrollPosition? _page;

  @override
  void initState() {
    super.initState();
    widget.app
      ..onFrame = ((frame) => _guarded(() => _framed(frame)))
      ..addListener(_listened);
    HardwareKeyboard.instance.addHandler(_input.keyed);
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
    _window = media.size.height;
    scene.ink.ratio = media.devicePixelRatio;
    WidgetsBinding.instance.addPostFrameCallback((_) => _resized());
    _around = {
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
      ..removeListener(_listened);
    HardwareKeyboard.instance.removeHandler(_input.keyed);
    _page?.removeListener(_look);
    _ticker.dispose();
    for (final (_, timer) in _timers.values) {
      timer.cancel();
    }
    _input.dispose();
    _assets.dispose();
    scene.dispose();
    super.dispose();
  }

  bool _guarded(void Function() act) {
    if (_broken) return false;
    try {
      act();
      return true;
    } on Object catch (error) {
      _broken = true;
      scheduleMicrotask(() {
        if (!mounted) return;
        widget.app.fail(
          error is AppRefused
              ? 'Liquid does not draw this App. ${error.message}'
              : 'Liquid cannot draw this App: $error',
        );
      });
      return false;
    }
  }

  void _loaded(CssFonts fonts) {
    scene.ink.fonts = fonts;
    scene.forget();
  }

  Json get _css => _tree!['css']! as Json;

  void _listened() => _guarded(_arrived);

  void _arrived() {
    final tree = widget.app.tree;
    if (tree == null || identical(tree, _tree) || !CssView.shows(tree)) return;
    admit(tree);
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
    scene.update(tree);
    _input.rebind();
    _retime();
    for (final box in scene.canvases) {
      _pendingFrames.add(box.canvas!);
    }
    _look();
    _pump();
    if (mounted) setState(() {});
  }

  double _visibleHeight() {
    final page = _page;
    final shown = page != null && page.hasViewportDimension
        ? page.viewportDimension
        : _window;
    return math.max(0, widget.height ?? shown);
  }

  @override
  void didUpdateWidget(CssView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.height != oldWidget.height) scheduleMicrotask(_resized);
  }

  void _resized() {
    if (mounted && _asked > 0 && _visibleHeight() != _height) _restyle();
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
        'height': _height = _visibleHeight(),
        ..._input.states,
      },
    });
  }

  void _sized(double width) {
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
    final box = scene.canvases
        .where((box) => box.canvas == frame['canvas'])
        .firstOrNull;
    if (box != null) {
      box.drawing = replay(
        frame['draw']! as List<Object?>,
        AppInk(fonts: scene.ink.fonts, images: _assets.image),
      );
      box.owner.record = null;
      scene.painted();
    }
    if (_pendingFrames.isNotEmpty) _pump();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      _sized(constraints.maxWidth);
      if (scene.root == null) return const SizedBox(height: 40);
      var parts = const <Widget>[];
      if (!_guarded(() => parts = _parts.build())) return const SizedBox();
      return DefaultTextStyle(
        style: const TextStyle(),
        child: SceneView(
          scene: scene,
          input: _input,
          guard: _guarded,
          children: parts,
        ),
      );
    },
  );
}
