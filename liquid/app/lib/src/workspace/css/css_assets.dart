import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';

import 'css_style.dart';
import 'css_value.dart';

final class CssAssets {
  CssAssets(this._files, this._changed);

  final Future<Json> Function() _files;
  final void Function() _changed;

  final _images = <String, ui.Image>{};
  final _asked = <String>{};
  Future<Json>? _held;
  var _disposed = false;

  static final _loaded = <String>{};
  static var _families = 0;

  CssFonts fonts = const CssFonts({}, '');

  Future<Uint8List?> _bytes(String name) async {
    final files = await (_held ??= _files());
    final text = files[name];
    return text is String
        ? base64Decode(text.replaceAll(RegExp(r'\s'), ''))
        : null;
  }

  ui.Image? image(String name) {
    if (name.endsWith('.svg')) return null;
    final held = _images[name];
    if (held == null && _asked.add(name)) unawaited(_load(name));
    return held;
  }

  Future<void> _load(String name) async {
    final bytes = await _bytes(name);
    if (bytes == null || _disposed) return;
    final codec = await ui.instantiateImageCodec(bytes);
    final frame = await codec.getNextFrame();
    codec.dispose();
    if (_disposed) return frame.image.dispose();
    _images[name] = frame.image;
    _changed();
  }

  void declare(List<Object?> faces) {
    if (faces.isEmpty || fonts.own.isNotEmpty) return;
    final prefix = 'app-${_families++}-';
    final families = <String, List<String>>{};
    for (final face in faces.whereType<Json>()) {
      families
          .putIfAbsent('${face['family']}', () => [])
          .add('${face['file']}');
    }
    fonts = CssFonts(families.keys.toSet(), prefix);
    for (final MapEntry(key: family, value: names) in families.entries) {
      unawaited(_register('$prefix$family', names));
    }
  }

  Future<void> _register(String family, List<String> names) async {
    if (!_loaded.add(family)) return;
    final loader = FontLoader(family);
    for (final name in names) {
      final bytes = await _bytes(name);
      if (bytes != null) {
        loader.addFont(Future.value(ByteData.sublistView(bytes)));
      }
    }
    await loader.load();
    if (!_disposed) _changed();
  }

  void dispose() {
    _disposed = true;
    for (final image in _images.values) {
      image.dispose();
    }
  }
}
