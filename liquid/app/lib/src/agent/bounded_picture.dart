import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'file_preview.dart';
import 'preview_failure.dart';

const _longestSide = 16384;
const _mostPixels = 32000000;

class PictureTooLarge implements Exception {
  const PictureTooLarge();
}

Future<ui.Codec> decodeBounded(
  Uint8List bytes,
  ImageDecoderCallback decode,
) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  try {
    final described = await ui.ImageDescriptor.encoded(buffer);
    final (width, height) = (described.width, described.height);
    described.dispose();
    if (width > _longestSide ||
        height > _longestSide ||
        width * height > _mostPixels) {
      throw const PictureTooLarge();
    }
  } on Object {
    buffer.dispose();
    rethrow;
  }
  return decode(buffer);
}

@immutable
class BoundedPicture extends ImageProvider<BoundedPicture> {
  const BoundedPicture(this.bytes);

  final Uint8List bytes;

  @override
  Future<BoundedPicture> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(
    BoundedPicture key,
    ImageDecoderCallback decode,
  ) => MultiFrameImageStreamCompleter(
    codec: decodeBounded(bytes, decode),
    scale: 1,
  );

  @override
  bool operator ==(Object other) =>
      other is BoundedPicture && identical(other.bytes, bytes);

  @override
  int get hashCode => identityHashCode(bytes);
}

Widget unshownPicture(BuildContext context, Object error, StackTrace? _) =>
    error is PictureTooLarge
    ? FailedPreview(previewFailure('image-too-large'))
    : unavailableFilePreview(context);
