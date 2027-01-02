import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/server_input.dart';

void main() {
  const cases =
      <(PhysicalKeyboardKey, LogicalKeyboardKey, String, String, int)>[
        (.keyY, .keyZ, 'KeyY', 'z', 90),
        (.digit1, .digit2, 'Digit1', '2', 50),
        (.numpadAdd, .numpadAdd, 'NumpadAdd', '+', 107),
        (.numpadEnter, .numpadEnter, 'NumpadEnter', 'Enter', 13),
        (.numpad1, .end, 'Numpad1', 'End', 35),
      ];
  for (final (physical, logical, code, key, number) in cases) {
    test('page receives $key from $code', () {
      final message = keyMessage(
        KeyDownEvent(
          physicalKey: physical,
          logicalKey: logical,
          timeStamp: Duration.zero,
        ),
        modifiers: key == 'z' ? 2 : 0,
      )!;
      expect(
        [message['code'], message['key'], message['keyCode'], message['text']],
        [code, key, number, key == 'Enter' ? '\r' : null],
      );
    });
  }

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
