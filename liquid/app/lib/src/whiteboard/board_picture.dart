import 'dart:ui';

import 'package:flutter/foundation.dart';

class BoardPicture() {
  Object? _look;
  Image? _image;

  @visibleForTesting
  int get bytes => switch (_image) {
    final image? => image.width * image.height * 4,
    null => 0,
  };

  void see(Object look) {
    if (look == _look) return;
    drop();
    _look = look;
  }

  Image? of(
    Object look,
    Size size,
    double pixelRatio,
    Offset within,
    void Function(Canvas canvas) draw,
  ) {
    if (look != _look || size.isEmpty) {
      see(look);
      return null;
    }
    return _image ??= _drawn(size, pixelRatio, within, draw);
  }

  static Image _drawn(
    Size size,
    double pixelRatio,
    Offset within,
    void Function(Canvas canvas) draw,
  ) {
    final recorder = PictureRecorder();
    draw(
      Canvas(recorder)
        ..translate(within.dx, within.dy)
        ..scale(pixelRatio),
    );
    final picture = recorder.endRecording();
    try {
      return picture.toImageSync(
        (size.width * pixelRatio + within.dx).ceil(),
        (size.height * pixelRatio + within.dy).ceil(),
      );
    } finally {
      picture.dispose();
    }
  }

  void drop() {
    _image?.dispose();
    _image = null;
  }
}
