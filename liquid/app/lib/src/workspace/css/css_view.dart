import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../../format.dart';
import '../../theme/theme.dart';
import '../app_address.dart';
import '../app_view.dart';
import '../table_cells.dart' show daysLocale;
import 'css_asks.dart';
import 'css_assets.dart';
import 'css_bitmap.dart';
import 'css_canvas.dart';
import 'css_elements.dart';
import 'css_events.dart';
import 'css_files.dart';
import 'css_find.dart';
import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_input.dart';
import 'css_limits.dart';
import 'css_parts.dart';
import 'css_render.dart';
import 'css_scene.dart';
import 'css_scroll.dart';
import 'css_shaders.dart';
import 'css_timers.dart';
import 'css_value.dart';
import 'css_zoomed.dart';

const _measureEvery = Duration(milliseconds: 100);
const _mostPasses = 5;

class const CssView({
  super.key,
  required final AppView app,
  final Widget? loading,
  final double? height,
  final bool full = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: app,
    builder: (_, _) {
      final now = app.opening;
      final placeholder = app.tree == null ? loading : null;
      if (now.shown) app.pictured = now;
      final before = now.shown ? null : app.pictured;
      return Stack(
        fit: .passthrough,
        children: [
          for (final opening in [?before, now])
            Offstage(
              key: ObjectKey(opening),
              offstage: opening == now && before != null,
              child: IgnorePointer(
                ignoring: opening != now,
                child: ExcludeFocus(
                  excluding: opening != now,
                  child: Semantics(
                    container: true,
                    explicitChildNodes: true,
                    label: placeholder == null ? 'App' : null,
                    child: CssOpening(
                      opening,
                      loading: placeholder,
                      height: height,
                      full: full,
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    },
  );
}

class const CssOpening(
  final AppOpening opening, {
  super.key,
  required final Widget? loading,
  required final double? height,
  required final bool full,
}) extends StatefulWidget {
  AppView get app => opening.app;

  @override
  State<CssOpening> createState() => CssViewState();
}

class CssViewState()
    extends State<CssOpening>
    with
        SingleTickerProviderStateMixin,
        AutomaticKeepAliveClientMixin,
        WidgetsBindingObserver {
  var _seen = false;

  @override
  bool get wantKeepAlive => widget.app.recent?.contains(_release) ?? false;

  @override
  void didHaveMemoryPressure() => _release();

  void _release() {
    if (widget.app.recent?.remove(_release) ?? false) updateKeepAlive();
  }

  void _remember() {
    final recent = widget.app.recent;
    if (recent == null || !widget.opening.current) return;
    final visible = _shown && _visible;
    if (visible == _seen) return;
    _seen = visible;
    if (!visible) {
      var pixels = _assets.pixels + _draws.hiddenPixels;
      for (final box in scene.canvases) {
        pixels += box.bitmap?.pixels ?? 0;
      }
      if (pixels > 4 * 1024 * 1024) _release();
      return;
    }
    recent
      ..remove(_release)
      ..add(_release);
    if (recent.length > 2) recent.first();
    updateKeepAlive();
  }

  late final _assets = CssAssets(widget.app, _loaded);
  late final scene = Scene(
    AppInk(
      fonts: CssFonts(),
      images: _assets.image,
      canvases: _draws.image,
      settled: _assets.settled,
      cut: _cut,
    ),
  );
  late final CanvasDraws _draws = CanvasDraws(
    shown: (id) => switch (elements[id]) {
      final box? when box.tag == 'canvas' => box.bitmap ??= CanvasBitmap(),
      _ => null,
    },
  );
  late final CssElements elements = CssElements(
    scene,
    (box) => input.texts[box.token],
  );
  late final CssEvents _events = CssEvents(
    scene: scene,
    opening: widget.opening,
    fresh: elements.fresh,
    now: (box) => input.now(box),
  );
  bool get loading => _assets.loading;
  late final _scrolls = CssScroll(
    scene,
    moved: _settle,
    scrolled: (box) => _events.later(box, 'onScroll'),
  );
  late final _files = CssFiles(opening: widget.opening, events: _events);
  late final input = CssInput(
    scene: scene,
    events: _events,
    scrolls: _scrolls,
    restyle: _restyle,
    visit: (href) {
      if (!mounted || !widget.opening.current) return;
      if (href.startsWith('row:')) {
        widget.app.openRow?.call(href);
        return;
      }
      unawaited(
        AppLinks.visit(context, webAddress(href), refused: widget.app.refused),
      );
    },
    pressed: _files.pressed,
    land: (box) => _listened(() => _asks.land(box)),
    refused: (notice) {
      if (mounted) widget.app.refused(notice);
    },
  );
  late final CssAsks _asks = CssAsks(
    opening: widget.opening,
    elements: elements,
    input: input,
    scrolls: _scrolls,
    files: _files,
    draws: _draws,
  );
  late final _find = CssFind(_asks);
  late final _timers = CssTimers(
    (id, interval) => widget.opening.send(id, const {}, interval: interval),
  );
  late final _parts = SceneParts(scene, input);
  late final Ticker _ticker = createTicker((elapsed) {
    _guarded(() => _tick(elapsed));
  });
  Json? _tree;
  Json _state = const {};
  Object get _held => _state['containers'] ?? const <String, Object?>{};
  int _measured = 0;
  var _settling = false;
  var _steadied = Duration.zero;
  Json _around = const {};
  late String _days;
  var _passes = 0;
  double _width = 0;
  double _window = 0;
  double _height = 0;
  Duration? _last;
  var _awaiting = false;
  var _restyleAgain = false;
  var _framing = false;
  var _beating = false;
  var _beat = 0;
  var _broken = false;
  final _notices = <String>{};
  var _turn = 0;
  int _asked = 0;
  var _shown = false;
  var _inView = true;
  var _surfaced = true;
  bool get _visible =>
      _surfaced && _inView && WidgetsBinding.instance.framesEnabled;
  final _pendingFrames = <int>{};
  final _drawnAt = <int, double>{};
  ScrollPosition? _page;
  ({Rect view, bool seen})? _place;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    scene.full = widget.full;
    widget.app
      ..onFrame = _frame
      ..addListener(_told);
    scene.happened = (box, moment) {
      final (:on, :name, :time) = moment;
      final kind = on == 'onTransitionEnd' ? 'propertyName' : 'animationName';
      _events.send([
        CssStep(on, box, value: {kind: name, 'elapsedTime': tidy(time)}),
      ]);
    };
    scene.hid = () {
      if (mounted) setState(() {});
    };
    WidgetsBinding.instance.addSemanticsEnabledListener(_speech);
    HardwareKeyboard.instance.addHandler(input.pressedKey);
    WidgetsBinding.instance.addPostFrameCallback(_follow);
    if (!CssShaders.ready) CssShaders.load().then((_) => _inked());
  }

  void _speech() => setState(() {});

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final page = Scrollable.maybeOf(context)?.position;
    if (page != _page) {
      _page?.removeListener(_look);
      _scrolls.page = _page = page?..addListener(_look);
    }
    final media = MediaQuery.of(context);
    final ws = context.ws;
    _window = media.size.height;
    _days = daysLocale(context);
    _around = {
      'dark': Theme.of(context).brightness == .dark,
      'reduced': media.disableAnimations,
      'contrast': media.highContrast,
      'inverted': media.invertColors,
      'scale': media.devicePixelRatio,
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
    _surfaced = Visibility.of(context);
    _showing();
    if (_width > 0) _restyle();
  }

  @override
  void dispose() {
    widget.app.recent?.remove(_release);
    WidgetsBinding.instance.removeObserver(this);
    WidgetsBinding.instance.removeSemanticsEnabledListener(_speech);
    widget.app.removeListener(_told);
    if (widget.app.onFrame == _frame) widget.app.onFrame = null;
    HardwareKeyboard.instance.removeHandler(input.pressedKey);
    _page?.removeListener(_look);
    _ticker.dispose();
    _find.dispose();
    _timers.clear();
    _files.closed = true;
    _scrolls.dispose();
    input.dispose();
    _assets.dispose();
    _draws.clear();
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
        if (!mounted || !widget.opening.current) return;
        widget.app.fail(
          error is AppRefused
              ? 'Liquid does not draw this App. ${error.message}'
              : 'Liquid cannot draw this App: $error',
        );
      });
      return false;
    }
  }

  void _cut(String notice) {
    if (!_notices.add(notice)) return;
    scheduleMicrotask(() {
      if (mounted) widget.app.refused(notice);
    });
  }

  void _loaded(CssFonts fonts) {
    scene.ink
      ..fonts = fonts
      ..renew();
    if (scene.root != null) _asks.settled();
    scene.forget();
  }

  void _inked() {
    if (mounted) scene.forget();
  }

  Json get _css => _tree!['css']! as Json;

  void _told() => _listened(_arrived);

  void _frame(Json frame) => _listened(() => _framed(frame));

  void _listened(void Function() act) {
    if (mounted && widget.opening.current) _guarded(act);
  }

  void _arrived() {
    final tree = widget.app.tree;
    if (tree == null || identical(tree, _tree)) return;
    admit(tree);
    _tree = tree;
    final css = _css;
    if (css['turn'] == _asked) _awaiting = false;
    _framing = false;
    if (!_shown) {
      if (css['turn'] == null) return _waited();
      _shown = true;
      widget.opening.shown = true;
    }
    _assets.declare(css['fonts']! as List);
    final version = number(css['version']).toInt();
    if (version != _events.version) _passes = 0;
    _events.version = version;
    _state = css;
    _format();
    _update(tree);
    _waited();
    elements.track();
    for (final box in scene.canvases) {
      _pendingFrames.add(box.canvas!);
    }
    _accept(css);
    _look();
    if (mounted) setState(() {});
  }

  bool _format() {
    final format = (days: _days, whole: clockIs24Hour);
    if (scene.kept.format == format) return false;
    scene.kept
      ..format = format
      ..hold(const []);
    return true;
  }

  void _update(Json tree) {
    scene.update(tree);
    input.rebind();
    _find.stale = true;
  }

  void _waited() {
    if (_restyleAgain && !_awaiting) _restyle();
  }

  double _visibleHeight() {
    final page = _page;
    final shown = page != null && page.hasViewportDimension
        ? page.viewportDimension
        : _window;
    return math.max(0, widget.height ?? shown);
  }

  void _follow(Duration _) {
    if (!mounted) return;
    WidgetsBinding.instance.addPostFrameCallback(_follow);
    if (_asked > 0 && _visibleHeight() != _height) _restyle();
    if (_placed() != _place) _look();
    _remember();
    _find.read();
    _run();
  }

  ({Rect view, bool seen})? _placed() {
    final box = context.findRenderObject();
    if (_page == null || box is! RenderBox) return null;
    if (!box.attached || !box.hasSize) return null;
    final viewport = RenderAbstractViewport.maybeOf(box) as RenderBox?;
    if (viewport == null) return null;
    final rect = MatrixUtils.transformRect(
      box.getTransformTo(viewport),
      Offset.zero & box.size,
    );
    if (!rect.isFinite) return (view: Rect.zero, seen: false);
    final window = Offset.zero & viewport.size;
    return (view: window.shift(-rect.topLeft), seen: rect.overlaps(window));
  }

  void _accept(Json css) {
    _timers.want((css['timers'] as List?) ?? const []);
    _events.heard(css);
    unawaited(_files.read(css['read']));
    _asks.draw((css['draws'] as List?) ?? const []);
    if (css['beat'] == _beat) _beating = false;
    _run();
    _settle();
  }

  void _settle() {
    final idle =
        !elements.watched &&
        !_events.airs('scroll') &&
        scene.containers.isEmpty &&
        _state['wait'] != true &&
        ((_state['asks'] as List?) ?? const []).isEmpty;
    if (idle || _settling) return;
    _settling = true;
    SchedulerBinding.instance
      ..addPostFrameCallback((_) {
        _settling = false;
        _listened(_settled);
      })
      ..ensureVisualUpdate();
  }

  void _settled() {
    if (scene.relayout) return _settle();
    _contain();
    _asks.run((_state['asks'] as List?) ?? const []);
    final boxes = elements.fresh();
    final render = number(_state['render']).toInt();
    final due = _state['wait'] == true && render != _measured;
    if (_asks.told && boxes.isEmpty && !due) return;
    _measured = render;
    _control({'op': 'measure', 'render': render, 'boxes': boxes});
  }

  void _contain() {
    if (_awaiting || _passes >= _mostPasses) return;
    final sizes = {
      for (final box in scene.containers)
        if (box.id case final id?)
          '$id': [
            for (final side in [box.contentRect.width, box.contentRect.height])
              tidy(side / box.style.zoom),
          ],
    };
    if (same(sizes, _held)) return;
    _state = {..._state, 'containers': sizes};
    _passes++;
    _restyle();
  }

  void _control(Json message) {
    _asks.tell();
    widget.opening.send(0, {...message, ...widget.opening.done});
  }

  void _restyle() {
    if (_awaiting || (widget.loading != null && widget.app.tree == null)) {
      _restyleAgain = true;
      return;
    }
    _restyleAgain = false;
    _awaiting = true;
    _asked = ++_turn;
    _control({
      'op': 'style',
      'turn': _asked,
      'version': _tree == null ? 0 : _css['version'],
      'around': {
        ..._around,
        'containers': _shown ? _held : const {},
        'width': _width,
        'ratio': scene.ink.ratio,
        'height': scene.view = _height = _visibleHeight(),
        if (_shown) ...input.states,
      },
    });
  }

  void _sized(double width) {
    if (width == _width) return;
    _width = width;
    _passes = 0;
    scheduleMicrotask(() {
      if (mounted) _restyle();
    });
  }

  void _look() {
    if (!mounted || scene.root == null) return;
    final place = _place = _placed();
    if (place case (:final view, seen: _)) {
      elements.window = view.topLeft * scene.scale & view.size * scene.scale;
      scene.look(
        view.top * scene.scale,
        view.bottom * scene.scale,
        _window * scene.scale,
      );
    }
    _inView = place?.seen ?? true;
    _showing();
    _settle();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) => _showing();

  void _showing() {
    _timers.paused = !_visible;
    _run();
    if (_visible) _pump();
  }

  bool get _looping => _state['animate'] == true;

  bool get _animated =>
      _looping || scene.canvases.any((box) => box.props['animate'] == true);

  void _run() {
    final run = _visible && (scene.moving || _animated);
    if (run && !_ticker.isActive) {
      _last = null;
      _steadied = Duration.zero;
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
    if (scene.moving && elapsed - _steadied > _measureEvery) {
      _steadied = elapsed;
      _settle();
    }
    if (_looping && !_beating) {
      _beating = true;
      _control({'op': 'animate', 'beat': ++_beat});
    }
    if (_animated) {
      for (final box in scene.canvases) {
        if (box.props['animate'] == true) _pendingFrames.add(box.canvas!);
      }
      _pump();
    }
    if (!scene.moving && !_animated) {
      _ticker.stop();
      _settle();
    }
  }

  void _pump() {
    if (_framing || !_visible || _pendingFrames.isEmpty) return;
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
    _control({
      'op': 'frame',
      'turn': -_turn,
      'canvas': index,
      'frame': {
        'time': scene.now,
        'dt': scene.now - before,
        'width': box.contentRect.width / box.style.zoom,
        'height': box.contentRect.height / box.style.zoom,
      },
    });
  }

  void _framed(Json frame) {
    if (frame['css'] case final Json css) {
      admitState(css);
      _accept(_state = css);
    }
    if (frame['canvas'] == null) return;
    _framing = false;
    final box = scene.canvases
        .where((box) => box.canvas == frame['canvas'])
        .firstOrNull;
    if (box != null) {
      scene.redraw(
        box,
        replay(
          frame['draw']! as List<Object?>,
          AppInk(
            fonts: scene.ink.fonts,
            images: _assets.image,
            canvases: _draws.image,
            cut: _cut,
          ),
        ),
      );
    }
    if (_pendingFrames.isNotEmpty) _pump();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return _find.around(LayoutBuilder(builder: _build));
  }

  Widget _build(BuildContext context, BoxConstraints constraints) {
    _sized(constraints.maxWidth);
    if (_shown && _format()) _guarded(() => _update(_tree!));
    if (widget.loading case final loading?) return loading;
    if (scene.root == null) return const SizedBox(height: 40);
    var parts = const <Widget>[];
    if (!_guarded(() => parts = _parts.build())) return const SizedBox();
    return DefaultTextStyle(
      style: const TextStyle(),
      child: Zoomed(
        by: 1 / scene.scale,
        child: FocusTraversalGroup(
          policy: OrderedTraversalPolicy(),
          child: Focus(
            focusNode: input.selection.focus,
            includeSemantics: false,
            skipTraversal: true,
            onKeyEvent: input.selection.key,
            onFocusChange: (on) {
              if (!on) input.selection.clear();
            },
            child: SceneView(
              scene: scene,
              input: input,
              guard: _guarded,
              children: parts,
            ),
          ),
        ),
      ),
    );
  }
}
