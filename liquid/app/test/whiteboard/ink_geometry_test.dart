import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';

void main() {
  group('packPoints and unpackPoints', () {
    test('reject a length that is not a whole number of points', () {
      expect(() => unpackPoints(Uint8List(13)), throwsFormatException);
    });
  });
}
