import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'app_surface_windows.dart' show emptyPage;
import 'app_surface.dart';

const _pages = MethodChannel('trial/page');
final class AndroidEngine implements AppEngine {
  static var way = 'texture';
  static final _open = <int, AndroidSurface>{};
  static final history = <Json>[];
  static var _next = 1;

  static Future<Object?> _heard(MethodCall call) async {
    final said = jsonDecode(call.arguments as String) as Json;
    if (said.containsKey('stage')) {
      history.add(said);
      return null;
    }
    final page = _open[said['id']];
    if (said['ended'] case final Object why) {
      if (page != null) unawaited(page.close());
      page?._said({'type': 'ended', 'why': why});
    } else if (said['said'] case final String text) {
      final given = jsonDecode(text) as Json;
      switch (given['type']) {
        case 'loaded':
          page?._loaded.complete();
        case 'areas':
          page?._areas = [
            for (final place in given['places']! as List)
              if ((place as List).cast<num>() case [final x, final y, final w, final h]) Rect.fromLTWH(x.toDouble(), y.toDouble(), w.toDouble(), h.toDouble()),
          ];
        case 'focused':
          page?.fieldKind = given['kind'] as String?;
        default:
          page?._said(given);
      }
    }
    return null;
  }

  static Future<T?> tell<T>(Json words) => _pages.invokeMethod<T>('tell', jsonEncode(words));

  @override
  Future<AppSurface> open(String script, void Function(Json said) said) async {
    _pages.setMethodCallHandler(_heard);
    final id = _next++;
    final page = _open[id] = AndroidSurface(id, said);
    await tell<void>({
      'op': 'open', 'id': page.id, 'html': emptyPage, 'w': 380, 'h': 400,
      'script': '$script\nconst tell = text => liquid.postMessage(text);\nconst surface = appSurface(value => tell(JSON.stringify(value)));\nglobalThis.surface = surface;\n'
          'liquid.onmessage = event => surface.hear(event.data);\ntell(\'{"type":"loaded"}\');',
    });
    try {
      await page._loaded.future.timeout(const Duration(seconds: 15));
    } on Object {
      await page.close();
      rethrow;
    }
    return page;
  }
}

final class AndroidSurface implements AppSurface {
  AndroidSurface(this.id, this._said);
  final int id;
  final void Function(Json said) _said;
  final _loaded = Completer<void>();
  var _areas = <Rect>[];
  String? fieldKind;
  @override
  void place(Rect inWindow) {}

  @override
  void window(double top, double height) {}

  @override
  Future<void> presented() => WidgetsBinding.instance.endOfFrame;

  void input(Json event) => unawaited(AndroidEngine.tell<void>({'id': id, ...event}));

  @override
  Future<void> tell(String message) async => input({'op': 'tell', 'text': message});

  @override
  void size(Size size) => input({'op': 'size', 'w': size.width, 'h': size.height.clamp(1,2048)});

  @override
  bool key(KeyEvent event) {
    if (event.logicalKey != LogicalKeyboardKey.tab) return false;
    input({
      'op': 'tab',
      'down': event is! KeyUpEvent,
      'shift': HardwareKeyboard.instance.isShiftPressed,
    });
    return true;
  }

  @override
  Future<void> focus({required bool on}) async => input({'op': 'focus', 'on': on});

  @override
  Future<ui.Image?> picture() async {
    final taken = await AndroidEngine.tell<Map<Object?, Object?>>({'op': 'picture', 'id': id});
    if (taken == null) return null;
    final done = Completer<ui.Image>();
    ui.decodeImageFromPixels(taken['bytes']! as Uint8List, taken['width']! as int, taken['height']! as int, ui.PixelFormat.rgba8888, done.complete);
    return done.future;
  }

  @override
  Future<void> close() async {
    if (AndroidEngine._open.remove(id) != null) await AndroidEngine.tell<void>({'op': 'close','id': id});
  }

  final _key = GlobalKey();

  @override
  Widget view() => Listener(
    key: _key,
    onPointerDown: (_) => _said(const {'type': 'taken'}),
    child: PlatformViewLink(
      viewType: 'page',
      surfaceFactory: (context, controller) => AndroidViewSurface(
        controller: controller as AndroidViewController,
        hitTestBehavior: PlatformViewHitTestBehavior.opaque,
        gestureRecognizers: {
          Factory<OneSequenceGestureRecognizer>(() => _InnerDrag(this)),
          Factory<OneSequenceGestureRecognizer>(LongPressGestureRecognizer.new),
        },
      ),
      onCreatePlatformView: (params) {
        final make = switch (AndroidEngine.way) {
          'hybrid' => PlatformViewsService.initExpensiveAndroidView,
          'hcpp' => PlatformViewsService.initHybridAndroidView,
          _ => PlatformViewsService.initSurfaceAndroidView,
        };
        return make(id: params.id, viewType: 'page', layoutDirection: TextDirection.ltr, creationParams: id, creationParamsCodec: const StandardMessageCodec(), onFocus: () => params.onFocusChanged(true))
          ..addOnPlatformViewCreatedListener(params.onPlatformViewCreated)
          ..create();
      },
    ),
  );

  bool owns(Offset global) {
    final box = _key.currentContext?.findRenderObject() as RenderBox?;
    return box != null && _areas.any((area) => area.contains(box.globalToLocal(global)));
  }
}
class _InnerDrag extends EagerGestureRecognizer {
  _InnerDrag(this.page);
  final AndroidSurface page;

  @override
  bool isPointerAllowed(PointerDownEvent event) => super.isPointerAllowed(event) && page.owns(event.position);
}
