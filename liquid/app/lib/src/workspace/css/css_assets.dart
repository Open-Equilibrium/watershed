import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show setEquals;
import 'package:flutter/services.dart';

import '../../rust/api/workspace.dart' show BridgeAppFonts;
import '../../theme/families.dart';
import '../app_view.dart';
import 'css_fonts.dart';
import 'css_limits.dart';
import 'css_value.dart';

final class CssAssets(
  final AppView _app,
  final void Function(CssFonts fonts) _changed,
) {
  final _images = <String, ui.Image>{};
  final _asked = <String>{};
  final _settled = <String>{};
  final _faces = <int, CssFace>{};
  final _later = <Timer>[];
  var _declared = false;
  int get pixels => _pixels;
  var _pixels = 0;
  var _ownBytes = 0;
  var _disposed = false;

  static final _loaded = <String, String?>{};
  static final _heads = <String, FontHead?>{};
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

  bool settled(String name) =>
      name.endsWith('.svg') || image(name) != null || _settled.contains(name);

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
    if (!_disposed) _changed(CssFonts({..._faces}));
  }

  Future<void> _picture(String name) async {
    final held = await _app.picture(name);
    if (held == null || _disposed) return;
    final buffer = await ui.ImmutableBuffer.fromUint8List(held.bytes);
    final file = await ui.ImageDescriptor.encoded(buffer);
    final pixels = file.width * file.height;
    final sides = {file.width, file.height};
    final told = setEquals(sides, {held.width, held.height});
    if (told &&
        pixels <= maxImagePixels &&
        _pixels + pixels <= maxImagesPixels) {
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
    final waiting = [
      for (final (index, face) in faces.take(maxAppFonts).indexed)
        (index, face! as Json),
    ];
    for (final (index, face) in waiting) {
      if (face['local']
          case [final String family, final int weight, final bool italic]
          when Families.system.holds(family)) {
        _faces[index] = CssFace(family, face, weight: weight, italic: italic);
      }
    }
    waiting.removeWhere(
      (entry) => entry.$2['file'] is! String || _faces.containsKey(entry.$1),
    );
    if (_faces.isNotEmpty) _changed(CssFonts({..._faces}));
    for (var side = 0; side < maxFontChecks; side++) {
      unawaited(_registered(waiting));
    }
  }

  Future<void> _registered(List<(int, Json)> waiting) async {
    while (waiting.isNotEmpty && !_disposed) {
      final (index, face) = waiting.removeAt(0);
      await _kept(_register(index, face));
    }
  }

  Future<void> _register(int index, Json face, [int tries = 1]) async {
    final BridgeAppFonts checked;
    try {
      checked = await _app.fonts(['${face['file']}'], [..._loaded.keys]);
    } on Object {
      if (tries >= maxFontTries || _disposed) rethrow;
      _later.add(
        Timer(Duration(seconds: 5 * tries), () {
          unawaited(_kept(_register(index, face, tries + 1)));
        }),
      );
      rethrow;
    }
    final key = checked.key;
    if (!_loaded.containsKey(key)) {
      final loading = _loading[key] ??= _load(key, checked.fonts);
      try {
        await loading;
      } finally {
        _loading.removeWhere((_, held) => identical(held, loading));
      }
    }
    if (_loaded[key] case final name?) {
      _faces[index] = CssFace(name, face, head: _heads[key]);
    }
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
    final name = '${CssFonts.own}$key';
    final loader = FontLoader(name);
    for (final font in fonts) {
      loader.addFont(Future.value(.sublistView(font)));
    }
    await loader.load();
    _heads[key] = headOf(fonts.first);
    _loaded[key] = name;
  }

  void dispose() {
    _disposed = true;
    for (final timer in _later) {
      timer.cancel();
    }
    for (final image in _images.values) {
      image.dispose();
    }
  }
}
