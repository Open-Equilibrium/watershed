import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';

import '../app_view.dart';
import 'css_fonts.dart';
import 'css_limits.dart';
import 'css_value.dart';

final class CssAssets {
  CssAssets(this._app, this._changed);

  final AppView _app;
  final void Function(CssFonts fonts) _changed;

  final _images = <String, ui.Image>{};
  final _asked = <String>{};
  final _settled = <String>{};
  final _families = <String, String>{};
  late final _files = _app.files();
  var _declared = false;
  var _pixels = 0;
  var _ownBytes = 0;
  var _disposed = false;

  static final _loaded = <String, String?>{};
  static final _loading = <String, Future<void>>{};
  static var _fontBytes = 0;

  ui.Image? image(String name) {
    if (name.endsWith('.svg')) return null;
    final held = _images[name];
    if (held == null && _asked.add(name)) {
      unawaited(_kept(_picture(name).whenComplete(() => _settled.add(name))));
    }
    return held;
  }

  bool settled(String name) => image(name) != null || _settled.contains(name);

  bool get loading => _open > 0;
  var _open = 0;

  Future<void> _kept(Future<void> loading) async {
    _open++;
    try {
      await loading;
    } on Object {
      if (_settled.isEmpty) return;
    } finally {
      _open--;
    }
    if (!_disposed) _changed(CssFonts(_families));
  }

  Future<String?> _text(String name) async {
    final text = (await _files)[name];
    return text is String ? text : null;
  }

  Uint8List _bytes(String text) =>
      base64Decode(text.replaceAll(RegExp(r'\s'), ''));

  Future<void> _picture(String name) async {
    final text = await _text(name);
    if (text == null || _disposed) return;
    final buffer = await ui.ImmutableBuffer.fromUint8List(_bytes(text));
    final file = await ui.ImageDescriptor.encoded(buffer);
    final pixels = file.width * file.height;
    if (pixels <= maxImagePixels && _pixels + pixels <= maxImagesPixels) {
      _pixels += pixels;
      final codec = await file.instantiateCodec();
      final image = (await codec.getNextFrame()).image;
      codec.dispose();
      if (_disposed) {
        image.dispose();
      } else {
        _images[name] = image;
      }
    }
    file.dispose();
    buffer.dispose();
  }

  void declare(List<Object?> faces) {
    if (faces.isEmpty || _declared) return;
    _declared = true;
    final families = <String, List<String>>{};
    for (final face in faces.take(maxAppFonts).cast<Json>()) {
      families
          .putIfAbsent('${face['family']}', () => [])
          .add('${face['file']}');
    }
    unawaited(_registered(families));
  }

  Future<void> _registered(Map<String, List<String>> families) async {
    for (final MapEntry(key: family, value: files) in families.entries) {
      if (_disposed) return;
      await _kept(_register(family, files));
    }
  }

  Future<void> _register(String family, List<String> files) async {
    final checked = await _app.fonts(files, [..._loaded.keys]);
    final key = checked.key;
    if (!_loaded.containsKey(key)) {
      final loading = _loading[key] ??= _load(key, checked.fonts);
      try {
        await loading;
      } finally {
        _loading.removeWhere((_, held) => identical(held, loading));
      }
    }
    if (_loaded[key] case final name?) _families[family] = name;
  }

  Future<void> _load(String key, List<Uint8List> fonts) async {
    final size = fonts.fold(0, (sum, font) => sum + font.length);
    final fits =
        _ownBytes + size <= maxAppFontBytes &&
        _fontBytes + size <= maxFontBytes;
    if (size == 0) _loaded[key] = null;
    if (size == 0 || !fits) return;
    _ownBytes += size;
    _fontBytes += size;
    final name = 'app-font-$key';
    final loader = FontLoader(name);
    for (final font in fonts) {
      loader.addFont(Future.value(ByteData.sublistView(font)));
    }
    await loader.load();
    _loaded[key] = name;
  }

  void dispose() {
    _disposed = true;
    for (final image in _images.values) {
      image.dispose();
    }
  }
}
