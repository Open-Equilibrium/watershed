import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/bounded_picture.dart';
import 'package:liquid/src/rust/api/files.dart';

import 'fake_backend.dart';
import 'preview_kit.dart';

int _checksum(List<int> bytes) {
  var sum = 0xFFFFFFFF;
  for (final byte in bytes) {
    sum ^= byte;
    for (var bit = 0; bit < 8; bit++) {
      sum = sum.isOdd ? sum >> 1 ^ 0xEDB88320 : sum >> 1;
    }
  }
  return sum ^ 0xFFFFFFFF;
}

Uint8List _number(int value) =>
    (ByteData(4)..setUint32(0, value)).buffer.asUint8List();

Uint8List _png(int width, int height) {
  final png = BytesBuilder()..add(base64Decode('iVBORw0KGgo='));
  for (final (name, content) in [
    ('IHDR', [..._number(width), ..._number(height), 8, 0, 0, 0, 0]),
    ('IDAT', zlib.encode(List.filled(height * (width + 1) % 100000, 0))),
    ('IEND', <int>[]),
  ]) {
    final named = [...ascii.encode(name), ...content];
    png
      ..add(_number(content.length))
      ..add(named)
      ..add(_number(_checksum(named)));
  }
  return png.toBytes();
}

const _refusal =
    'Image previews are limited to 32 megapixels and 16,384 pixels per side.';

void main() {
  Future<void> decoded(WidgetTester tester) async {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a picture is measured before any of it is decoded', (
    tester,
  ) async {
    await tester.runAsync(() async {
      for (final (width, height, refused) in [
        (16384, 1, false),
        (16385, 1, true),
        (1, 16385, true),
        (8000, 4000, false),
        (8000, 4001, true),
      ]) {
        var decoding = false;
        final loaded = decodeBounded(_png(width, height), (
          buffer, {
          getTargetSize,
        }) {
          decoding = true;
          return PaintingBinding.instance.instantiateImageCodecWithSize(
            buffer,
            getTargetSize: getTargetSize,
          );
        });
        if (refused) {
          await expectLater(loaded, throwsA(isA<PictureTooLarge>()));
        } else {
          (await loaded).dispose();
        }
        expect(decoding, !refused, reason: '$width × $height');
      }
    });
  });

  testWidgets(
    'a file or a notebook output says when its picture is too large',
    (tester) async {
      final huge = BridgeFileAsset(
        mimeType: 'image/png',
        bytes: _png(30000, 30000),
      );
      final session = FakeSession()
        ..assets['huge.png'] = huge
        ..assets['broken.png'] = assetFile('')
        ..assets['plot.ipynb'] = assetFile(
          jsonEncode({
            'nbformat': 4,
            'metadata': <String, Object?>{},
            'cells': [
              {
                'cell_type': 'code',
                'source': 'plot()',
                'outputs': [
                  {
                    'output_type': 'display_data',
                    'data': {'image/png': base64Encode(huge.bytes)},
                  },
                ],
              },
            ],
          }),
        );
      final files = await openFile(tester, session, 'huge.png');
      await decoded(tester);
      expect(find.text(_refusal), findsOneWidget);
      files.open('broken.png');
      await decoded(tester);
      expect(find.text('Unable to load file preview.'), findsOneWidget);
      files.open('plot.ipynb');
      await decoded(tester);
      expect(find.text(_refusal), findsOneWidget);
    },
  );
}
