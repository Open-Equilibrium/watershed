import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'app_surface.dart';

abstract interface class AppLink {
  Stream<String> get trees;
  void send(int handler, String value);
  Future<(Uint8List, String)?> asset(String name);
}

final class AppHeld(final AppLink link, final AppSurfaces surfaces)
    extends ChangeNotifier {
  this {
    _trees = link.trees.listen(_tree);
    surfaces._apps.add(this);
  }

  late final StreamSubscription<String> _trees;
  AppSurface? surface;
  ui.Image? picture;
  Uint8List? _packed;
  String? _first;
  Object? _kept;
  Completer<void>? _ready;
  Completer<Object?>? _keeps;
  Future<void>? _change;
  double? height;
  double width = 0;
  (double, double)? Function() sight = () => null;
  Rect? Function() place = () => null;
  Json around = const {};
  double window = 0;
  bool showsPicture = false;
  bool focused = false;
  bool gone = false;
  bool _whole = false;
  bool _tried = false;
  bool _opening = false;
  bool _stale = false;
  final _away = Stopwatch()..start();
  int _turn = 0;
  bool drawn = false;
  var _messages = 0;
  void Function(Json said)? heard;

  bool get live => surface != null;
  bool get known => _tried && !(_stale && _away.elapsed > surfaces.refresh);
  bool get seen => distance == 0;

  double get distance {
    final at = sight();
    if (at == null) return double.infinity;
    final (top, view) = at;
    final tall = height ?? surfaces.guess;
    if (top >= tall) return top - tall + 1;
    return top + view <= 0 ? 1 - top - view : 0;
  }

  void see({required bool on}) {
    final (top, view) = sight() ?? (0.0, window);
    tell('seen', {'seen': on, 'top': top, 'height': view});
    if (place() case final at? when on) {
      surface
        ?..place(at)
        ..window(at.top + top, view);
    }
  }

  void renew(Json next) {
    around = next;
    if (live) return tell('around', {'next': next});
    _tried = false;
    surfaces.plan();
  }

  bool get showsLive => live && !(showsPicture && surfaces.still);

  void tell(String what, [Json args = const {}]) =>
      unawaited(surface?.tell(jsonEncode({'what': what, ...args})));

  void _tree(String text) {
    _messages++;
    if (_messages == 1) note('worker sent the content');
    _first = _messages == 1 ? text : null;
    final on = surface;
    if (on == null) {
      _stale = drawn;
      return surfaces._later();
    }
    if (_whole) {
      if (!text.contains('"whole":true')) return;
      _whole = false;
    }
    unawaited(on.tell('{"what":"take","tree":$text}'));
  }

  void note(String name, [double? at]) => surfaces.noted?.call(
    this,
    name,
    at ?? DateTime.now().microsecondsSinceEpoch / 1000,
  );

  void _said(Json said) {
    switch (said['type']) {
      case 'mark':
        note('page: ${said['name']}', (said['at']! as num).toDouble());
      case 'send':
        link.send((said['handler']! as num).toInt(), said['value']! as String);
      case 'asset':
        unawaited(_asset(said['name']! as String));
      case 'height':
        final next = (said['height']! as num).toDouble();
        if (height == null) note('height known');
        if (next != height) {
          height = next.clamp(1, 210000);
          surface?.size(Size(width, height!));
          notifyListeners();
        }
      case 'ready':
        final ready = _ready;
        _ready = null;
        ready?.complete();
      case 'kept':
        _keeps?.complete(said['state']);
        _keeps = null;
      case 'ended':
        surface = null;
        _ready?.complete();
        _keeps?.complete(null);
        _ready = _keeps = null;
        notifyListeners();
        surfaces.plan();
      default:
        heard?.call(said);
    }
  }

  Future<void> _asset(String name) async {
    final on = surface;
    final found = await link.asset(name);
    if (found == null || surface != on) return;
    tell('asset', {
      'name': name,
      'text': base64Encode(found.$1),
      'kind': found.$2,
    });
  }

  Future<void> ready() async {
    while (!gone && (!showsLive || _change != null)) {
      await surfaces.changed;
    }
  }

  Future<void> settled({bool drawn = false}) {
    if (surface == null) return Future.value();
    final ready = _ready ??= Completer();
    tell('settle', {'drawn': drawn});
    return ready.future.timeout(
      const Duration(milliseconds: 1500),
      onTimeout: () {},
    );
  }

  Future<void> _bring() async {
    final watch = Stopwatch()..start();
    note('asks for an engine');
    final fresh = await surfaces._take(this);
    note('has an engine');
    if (gone) return fresh.close();
    surface = fresh;
    notifyListeners();
    fresh.size(Size(width, height ?? 400));
    tell('start', {
      'options': {
        'height': window,
        'around': around,
        'marks': surfaces.noted != null,
        'quick': surfaces.quick,
        'bars': surfaces.bars,
        'rules': surfaces.rules,
      },
      'kept': _kept,
    });
    final first = _first;
    if (first != null) {
      unawaited(fresh.tell('{"what":"take","tree":$first}'));
    } else if (_messages > 0) {
      _whole = true;
      link.send(0, '{"op":"whole"}');
    }
    showsPicture = picture != null;
    await settled();
    if (gone || surface != fresh) return;
    drawn = true;
    note('called drawn');
    surfaces.times.add(watch.elapsedMicroseconds / 1000);
    notifyListeners();
    if (!seen) see(on: false);
    _tried = true;
    _stale = false;
    if (seen) await _uncover();
  }

  Future<void> _uncover() async {
    final turn = ++_turn;
    notifyListeners();
    see(on: true);
    if (surfaces.quick) {
      if (!showsPicture) return;
      await WidgetsBinding.instance.endOfFrame;
      await settled(drawn: true);
      await surface?.presented().timeout(
        const Duration(milliseconds: 500),
        onTimeout: () {},
      );
    } else {
      for (var frame = 0; frame < 3; frame++) {
        await WidgetsBinding.instance.endOfFrame;
      }
      await settled();
      await WidgetsBinding.instance.endOfFrame;
    }
    if (surfaces.still || gone || turn != _turn) return;
    showsPicture = false;
    if (surfaces._since case final since?) {
      surfaces.wakes.add(since.elapsedMicroseconds / 1000);
    }
    if (focused) unawaited(surface?.focus(on: true));
    notifyListeners();
  }

  Future<void> snap() async {
    if ((height ?? 0) > 2048 && surfaces.covers) return;
    final on = surface;
    note('picture asked');
    final taken = await on?.picture();
    note('picture taken');
    if (taken == null) return;
    if (gone || surface != on) return taken.dispose();
    picture?.dispose();
    picture = taken;
    _packed = null;
    notifyListeners();
  }

  Future<void> _cover() async {
    _turn++;
    see(on: false);
    await snap();
    if (!surfaces.moving || picture == null) return;
    showsPicture = true;
    notifyListeners();
  }

  Future<void> _leave() async {
    if (picture == null || !surfaces.moving) await snap();
    final keeps = _keeps = Completer();
    tell('keep');
    _kept = await keeps.future.timeout(
      const Duration(milliseconds: 500),
      onTimeout: () => null,
    );
    if (gone || surfaces.moving || focused || distance == 0) return;
    final old = surface;
    surface = null;
    _away.reset();
    showsPicture = picture != null;
    notifyListeners();
    await WidgetsBinding.instance.endOfFrame;
    await old?.close();
  }

  Future<void> _pack() async {
    final held = picture;
    if (held == null) return;
    if (_packed != null) {
      picture = null;
      notifyListeners();
      return held.dispose();
    }
    final bytes = await held.toByteData(format: .png);
    if (bytes == null || gone || picture != held) return;
    _packed = bytes.buffer.asUint8List();
    picture = null;
    notifyListeners();
    held.dispose();
  }

  Future<void> _unpack() async {
    final packed = _packed;
    if (picture != null || packed == null || _opening) return;
    _opening = true;
    final codec = await ui.instantiateImageCodec(packed);
    final frame = await codec.getNextFrame();
    codec.dispose();
    _opening = false;
    if (gone || picture != null) return frame.image.dispose();
    picture = frame.image;
    showsPicture = true;
    notifyListeners();
  }

  void _run(Future<void> Function() change) {
    if (_change != null) return;
    _change = change().whenComplete(() {
      _change = null;
      surfaces.plan();
    });
  }

  @override
  void dispose() {
    gone = true;
    surfaces._apps.remove(this);
    unawaited(_trees.cancel());
    unawaited(surface?.close());
    picture?.dispose();
    super.dispose();
    surfaces.plan();
  }
}

typedef _Slot = (AppSurface, void Function(void Function(Json said)));

final class AppSurfaces({
  required final AppEngine engine,
  required final String script,
  final bool covers = false,
  final bool ticks = false,
  final int limit = 3,
  final int spares = 1,
  final double near = 600,
  final double packed = 2400,
  final double guess = 40,
  final int turns = 99,
  final int batch = 1,
  final int eager = 0,
  final int rest = 120,
  final bool quick = false,
  final bool bars = false,
  final bool rules = false,
  final bool ready = false,
  final void Function(AppHeld app, String name, double at)? noted,
  final Duration refresh = const Duration(seconds: 5),
}) {
  final _apps = <AppHeld>{};
  final _spare = <_Slot>[];
  _Slot? _next;
  final times = <double>[];
  final wakes = <double>[];
  bool moving = false;
  bool get still => moving && eager < 2;
  bool _planned = false;
  Timer? _rest;
  Timer? _wait;
  Stopwatch? _since;
  Future<void>? _making;

  Future<void> get changed => Future.delayed(const Duration(milliseconds: 8));
  Iterable<AppHeld> get apps => _apps;
  int get lives => _apps.where((app) => app.live).length + _spare.length + (_next == null ? 0 : 1);

  Future<_Slot> _make() async {
    void Function(Json said)? hear;
    final surface = await engine.open(script, (said) => hear?.call(said));
    return (surface, (listener) => hear = listener);
  }

  Future<AppSurface> _take(AppHeld app) async {
    final reserved = _next;
    _next = null;
    if (reserved == null && _spare.isEmpty) await _making;
    final (surface, bind) = reserved ??
        (_spare.isEmpty ? await _make() : _spare.removeLast());
    bind(app._said);
    return surface;
  }

  Future<AppSurface> prepare() async {
    final slot = _next ??= await _make();
    return slot.$1;
  }

  void _fill() {
    if (moving || _making != null || _spare.length >= spares) return;
    if (!ready && (_apps.isEmpty || _apps.every((app) => app.live))) return;
    if (ready && _apps.any((app) => app._change != null)) return;
    _making = _make().then((made) {
      _making = null;
      _spare.add(made);
      plan();
    });
  }

  void scrolled() {
    if (ticks) {
      for (final app in _apps) {
        if (app.live) app.see(on: app.seen);
      }
    }
    if (!moving) {
      moving = true;
      for (final app in _apps) {
        if (covers && app.live && !app.focused && app.distance < near && !app.showsPicture) {
          unawaited(app._cover());
        }
      }
    }
    _rest?.cancel();
    _since = Stopwatch()..start();
    _rest = Timer(Duration(milliseconds: rest), () {
      moving = false;
      for (final app in _apps) {
        if (!app.live) continue;
        if (app.seen && app.showsPicture) {
          unawaited(app._uncover());
        } else {
          app.see(on: app.seen);
        }
      }
      plan();
    });
    for (final app in _apps) {
      if (app.distance < near) unawaited(app._unpack());
    }
    if (eager > 0 && !_apps.any((app) => app._change != null)) {
      final next = _apps.where((app) => !app.live && app.distance < near);
      if (next.isNotEmpty) {
        final app = next.reduce((a, b) => a.distance <= b.distance ? a : b);
        app._run(app._bring);
      }
    }
  }

  void _later() => _wait ??= Timer(refresh, () {
    _wait = null;
    plan();
  });

  void plan() {
    if (_planned) return;
    _planned = true;
    scheduleMicrotask(() {
      _planned = false;
      _plan();
    });
  }

  void _plan() {
    if (moving) return;
    final order = [
      for (final app in _apps)
        if (app.width > 0) (app, app.focused ? -1.0 : app.distance),
    ]..sort((a, b) => a.$2.compareTo(b.$2));
    final wanted = <AppHeld>{
      for (final (index, (app, far)) in order.indexed)
        if (far <= 0 || index < limit && far < near) app,
    };
    final busy = _apps.any((app) => app._change != null);
    if (!busy && wanted.every((app) => app.live)) {
      for (final (app, _) in order.where((one) => !one.$1.known).take(batch)) {
        wanted.add(app);
      }
    }
    var room = turns - _apps.where((app) => app._change != null).length;
    for (final (app, far) in order) {
      if (wanted.contains(app)) {
        if (!app.live && app._change == null && room > 0) {
          room--;
          app._run(app._bring);
        }
      } else if (app.live && (app.known || far > near)) {
        app._run(app._leave);
      }
      if (!app.live && far > packed && app.picture != null) {
        app._run(app._pack);
      }
      if (far < near) unawaited(app._unpack());
    }
    if (_spare.length > spares) unawaited(_spare.removeLast().$1.close());
    _fill();
    if (_apps.isEmpty && !ready) {
      for (final (surface, _) in _spare) {
        unawaited(surface.close());
      }
      _spare.clear();
    }
  }
}
