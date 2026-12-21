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
  final _families = <String, String>{};
  late final _files = _app.files();
  var _declared = false;
  var _pixels = 0;
  var _disposed = false;

  static final _loaded = <String, String>{};
  static var _fontBytes = 0;

  ui.Image? image(String name) {
    if (name.endsWith('.svg')) return null;
    final held = _images[name];
    if (held == null && _asked.add(name)) unawaited(_kept(_load(name)));
    return held;
  }

  Future<void> _kept(Future<void> loading) async {
    try {
      await loading;
    } on Object {
      return;
    }
    if (!_disposed) _changed(CssFonts(_families));
  }

  Future<String?> _text(String name) async {
    final text = (await _files)[name];
    return text is String ? text : null;
  }

  Uint8List _bytes(String text) =>
      base64Decode(text.replaceAll(RegExp(r'\s'), ''));

  Future<void> _load(String name) async {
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
    for (final face in faces.cast<Json>()) {
      families
          .putIfAbsent('${face['family']}', () => [])
          .add('${face['file']}');
    }
    for (final MapEntry(key: family, value: names) in families.entries) {
      unawaited(_kept(_register(family, names)));
    }
  }

  Future<void> _register(String family, List<String> names) async {
    final texts = [for (final name in names) ?await _text(name)];
    final key = [
      _app.block,
      family,
      for (final text in texts) '${text.length}-${text.hashCode}',
    ].join('/');
    if (_loaded[key] case final known?) {
      _families[family] = known;
      return;
    }
    final files = texts.map(_bytes).toList();
    final size = files.fold(0, (sum, file) => sum + file.length);
    if (_fontBytes + size > maxFontBytes) return;
    _fontBytes += size;
    final name = 'app-font-${_loaded.length}';
    _loaded[key] = name;
    final loader = FontLoader(name);
    for (final file in files) {
      loader.addFont(Future.value(ByteData.sublistView(file)));
    }
    await loader.load();
    _families[family] = name;
  }

  void dispose() {
    _disposed = true;
    for (final image in _images.values) {
      image.dispose();
    }
  }
}
