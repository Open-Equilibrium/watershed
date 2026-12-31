import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'app_surface.dart';

const _pages = MethodChannel('trial/app-page');

final class WebKitEngine() implements AppEngine {
  this {
    _pages.setMethodCallHandler((call) async {
      final said = call.arguments as Map;
      _open[said['id']]?.call((said['said'] as Map).cast());
    });
  }

  final _open = <int, void Function(Json said)>{};
  int _next = 1;

  @override
  Future<AppSurface> open(String script, void Function(Json said) said) async {
    final id = _next++;
    final loaded = Completer<void>();
    _open[id] = (given) {
      if (given['type'] != 'loaded') return said(given);
      loaded.complete();
    };
    await _pages.invokeMethod<void>('open', {'id': id, 'script': script});
    await loaded.future;
    return WebKitSurface(id, () => _open.remove(id));
  }
}

final class WebKitSurface(final int id, final void Function() _gone)
    implements AppSurface {
  late final Widget _view = AppKitView(
    key: ValueKey(id),
    viewType: 'trial/app-page',
    creationParams: id,
    creationParamsCodec: const StandardMessageCodec(),
  );

  Future<T?> call<T>(String method, [Json args = const {}]) =>
      _pages.invokeMethod<T>(method, {'id': id, ...args});

  Future<Object?> run(String code, [Json values = const {}]) =>
      call<Object>('run', {'code': code, 'values': values});

  @override
  Future<void> tell(String message) => call('tell', {'text': message});

  @override
  void size(Size size) => unawaited(
    call<void>('size', {'width': size.width, 'height': size.height}),
  );

  @override
  void place(Rect inWindow) {}

  @override
  void window(double top, double height) =>
      unawaited(call<void>('window', {'top': top, 'height': height}));

  @override
  Future<void> presented() => call('presented');

  @override
  bool key(KeyEvent event) => false;

  @override
  Widget view() => _view;

  @override
  Future<ui.Image?> picture() async {
    final taken = await call<Map<Object?, Object?>>('picture');
    if (taken == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(
      taken['bytes']! as Uint8List,
      taken['width']! as int,
      taken['height']! as int,
      .bgra8888,
      done.complete,
    );
    return done.future;
  }

  @override
  Future<void> focus({required bool on}) => call('focus', {'on': on});

  @override
  Future<void> close() async {
    _gone();
    await call<void>('close');
  }
}
