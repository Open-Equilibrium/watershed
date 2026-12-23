import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_heights.dart';

void main() {
  test('a line measured after its guess changed moves the lines below it', () {
    var guess = 20.0;
    final heights = LineHeights(3)..reset(3, (_) => guess);
    expect(heights.top(2), 40);
    guess = 40;
    expect(heights.measure(0, 40), isTrue);
    expect(heights.top(1), 40);
    expect(heights.measure(0, 40), isFalse);
  });
}
