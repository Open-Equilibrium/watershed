import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/server_input.dart';

void main() {
  test('presses count as double clicks only when close in time and place', () {
    final clicks = ClickCounter();
    int click(double x, double y, int ms) =>
        clicks.press('left', Offset(x, y), Duration(milliseconds: ms));
    expect(click(10, 10, 0), 1);
    expect(click(12, 11, 300), 2);
    expect(click(12, 11, 2000), 1);
    expect(click(40, 11, 2100), 1);
  });
}
