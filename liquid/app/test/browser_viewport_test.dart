import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

void main() {
  test('a locked ratio keeps the other side at the device minimum', () {
    final size = sizeAtAspectRatio(240, 3, byWidth: true);
    expect((size.width, size.height), (720, 240));
  });
}
