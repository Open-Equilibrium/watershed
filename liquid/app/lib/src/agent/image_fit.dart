import 'package:flutter/services.dart';

enum ImageRefusal { tooLarge, unreadable }

class ImageRefused implements Exception {
  const ImageRefused(this.reason);

  final ImageRefusal reason;
}

typedef FittedImage = ({Uint8List bytes, bool jpeg});

typedef ImageFit = Future<FittedImage?> Function(
  Uint8List bytes, {
  required bool resize,
  required int maxBytes,
});

const _maxEdge = 2000;

Future<FittedImage?> fitImage(
  Uint8List bytes, {
  required bool resize,
  required int maxBytes,
}) async {
  try {
    final fitted = await const MethodChannel('liquid/image')
        .invokeMapMethod<String, Object?>('fit', {
          'bytes': bytes,
          'resize': resize,
          'maxEdge': _maxEdge,
          'maxBytes': maxBytes,
        });
    return fitted == null
        ? null
        : (bytes: fitted['bytes']! as Uint8List, jpeg: fitted['jpeg']! as bool);
  } on MissingPluginException {
    return null;
  } on PlatformException catch (error) {
    throw ImageRefused(
      ImageRefusal.values.asNameMap()[error.code] ?? ImageRefusal.unreadable,
    );
  }
}
