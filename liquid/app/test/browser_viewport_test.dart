import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

void main() {
  test('the typed axis keeps the ratio within dimension and pixel limits', () {
    for (final (desired, ratio, byWidth, expected) in [
      (800, 4 / 3, true, (800, 600)),
      (100, 1.0, true, (240, 240)),
      (240, 3.0, true, (720, 240)),
      (3840, 1.0, true, (2880, 2880)),
      (600, 4 / 3, false, (800, 600)),
      (3840, 4 / 3, false, (3325, 2494)),
      (3840, 0.5, false, (1920, 3840)),
      (100, 1.0, false, (240, 240)),
    ]) {
      final size = sizeAtAspectRatio(
        desired.toDouble(),
        ratio,
        byWidth: byWidth,
      );
      expect(
        (size.width, size.height),
        expected,
        reason: 'byWidth=$byWidth, desired=$desired, ratio=$ratio',
      );
    }
  });
}
