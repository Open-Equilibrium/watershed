import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:liquid/src/workspace/web/web_linux.dart';

import 'app_surface.dart';

const _channel = MethodChannel('liquid/web');

final class LinuxEngine() implements AppEngine {
  this {
    const MethodChannel('liquid/app-events').setMethodCallHandler((call) async {
      final args = call.arguments as Map;
      final receive = _pages[args['id']];
      if (receive == null) return false;
      switch (call.method) {
        case 'app':
          receive(jsonDecode(args['url'] as String) as Json);
        case 'gone':
          receive({'type': 'ended'});
        case 'entered':
          receive({'type': 'taken'});
      }
      return false;
    });
  }

  final _pages = <int, void Function(Json)>{};
  int _next = -1;

  @override
  Future<AppSurface> open(String script, void Function(Json) said) async {
    final id = _next--;
    final ready = Completer<void>();
    final surface = LinuxSurface(id, () => _pages.remove(id));
    _pages[id] = (message) {
      if (message['type'] == 'loaded') {
        if (!ready.isCompleted) ready.complete();
      } else if (message['type'] == 'ended') {
        if (!ready.isCompleted) {
          ready.completeError(StateError('App renderer ended while opening'));
        } else {
          unawaited(surface.close());
          said(message);
        }
      } else {
        said(message);
      }
    };
    try {
      await surface.call('appOpen', {'script': script});
      await ready.future.timeout(const Duration(seconds: 12));
      return surface;
    } on Object {
      await surface.close();
      rethrow;
    }
  }
}

final class LinuxSurface(final int id, final VoidCallback forget)
    implements AppSurface {
  Future<void> call(String method, [Json args = const {}]) =>
      _channel.invokeMethod<void>(method, {'id': id, ...args});

  @override
  Future<void> tell(String message) => call('appTell', {'text': message});

  @override
  void size(Size size) => unawaited(
    call('appSize', {'width': size.width.round(), 'height': size.height.round()}),
  );

  @override
  void place(Rect inWindow) {}

  @override
  void window(double top, double height) {}

  @override
  Future<void> presented() => WidgetsBinding.instance.endOfFrame;

  @override
  bool key(KeyEvent event) => false;

  @override
  Widget view() => LinuxWebView(id, key: ValueKey(id));

  @override
  Future<ui.Image?> picture() async {
    final frame = await _channel.invokeMapMethod<String, Object?>('appPicture', {'id': id});
    if (frame == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(
      frame['bytes']! as Uint8List,
      frame['width']! as int,
      frame['height']! as int,
      ui.PixelFormat.bgra8888,
      done.complete,
    );
    return done.future;
  }

  @override
  Future<void> focus({required bool on}) => call(on ? 'focus' : 'appBlur');

  @override
  Future<void> close() {
    forget();
    return call('close');
  }
}
