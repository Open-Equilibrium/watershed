import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui';

import 'css_limits.dart';

Image pixelsOf(String packed, int width, int height) {
  final pixels = Uint8List(width * height * 4);
  final filled = _Filled(pixels);
  try {
    zlib.decoder.startChunkedConversion(filled)
      ..add(base64.decode(packed))
      ..close();
  } on FormatException {
    filled.at = -1;
  }
  if (filled.at != pixels.length) {
    throw const AppRefused('A canvas draws pixels nobody can read.');
  }
  if (!ImageFilter.isShaderFilterSupported) {
    return _painted(pixels, width, height);
  }
  for (var at = 0; at < pixels.length; at += 4) {
    final alpha = pixels[at + 3];
    if (alpha == 255) continue;
    for (var part = at; part < at + 3; part++) {
      pixels[part] = (pixels[part] * alpha + 127) ~/ 255;
    }
  }
  return decodeImageFromPixelsSync(pixels, width, height, PixelFormat.rgba8888);
}

Image _painted(Uint8List pixels, int width, int height) {
  final recorder = PictureRecorder();
  final canvas = Canvas(recorder);
  final colours = pixels.buffer.asByteData();
  for (var y = 0; y < height; y++) {
    final (places, shades) = (<double>[], <int>[]);
    int at(int x) => colours.getUint32((y * width + x) * 4);
    for (var x = 0, start = 0; x < width; x++) {
      if (x + 1 < width && at(x + 1) == at(x)) continue;
      final (left, right) = (start.toDouble(), x + 1.0);
      final (top, bottom) = (y.toDouble(), y + 1.0);
      final colour = at(x);
      start = x + 1;
      if (colour & 255 == 0) continue;
      places
        ..addAll([left, top, right, top, left, bottom])
        ..addAll([right, top, right, bottom, left, bottom]);
      shades.addAll(List.filled(6, colour >> 8 | (colour & 255) << 24));
    }
    if (shades.isEmpty) continue;
    final row = Vertices.raw(
      VertexMode.triangles,
      Float32List.fromList(places),
      colors: Int32List.fromList(shades),
    );
    canvas.drawVertices(row, BlendMode.dst, Paint());
    row.dispose();
  }
  final picture = recorder.endRecording();
  final image = picture.toImageSync(width, height);
  picture.dispose();
  return image;
}

final class _Filled implements Sink<List<int>> {
  _Filled(this._pixels);

  final Uint8List _pixels;
  int at = 0;

  @override
  void add(List<int> data) {
    if (at + data.length > _pixels.length) {
      throw const FormatException('too many pixels');
    }
    _pixels.setAll(at, data);
    at += data.length;
  }

  @override
  void close() {}
}
