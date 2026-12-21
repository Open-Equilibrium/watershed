import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/server_input.dart';

void main() {
  test('a key reaches the page by its DOM key, code, key code and text', () {
    for (final ((physical, logical), char, modifiers, (key, code, number, text))
        in [
          (
            (PhysicalKeyboardKey.keyA, LogicalKeyboardKey.keyA),
            'A',
            8,
            ('A', 'KeyA', 65, 'A'),
          ),
          (
            (PhysicalKeyboardKey.enter, LogicalKeyboardKey.enter),
            '\r',
            0,
            ('Enter', 'Enter', 13, '\r'),
          ),
          (
            (PhysicalKeyboardKey.keyC, LogicalKeyboardKey.keyC),
            'c',
            4,
            ('c', 'KeyC', 67, null),
          ),
          (
            (PhysicalKeyboardKey.digit0, LogicalKeyboardKey.digit0),
            ')',
            8,
            (')', 'Digit0', 48, ')'),
          ),
          (
            (PhysicalKeyboardKey.f12, LogicalKeyboardKey.f12),
            null,
            0,
            ('F12', 'F12', 123, null),
          ),
        ]) {
      final event = KeyDownEvent(
        physicalKey: physical,
        logicalKey: logical,
        character: char,
        timeStamp: Duration.zero,
      );
      expect(keyMessage(event, modifiers: modifiers), {
        'type': 'key',
        'action': 'down',
        'key': key,
        'code': code,
        'keyCode': number,
        'text': ?text,
        'modifiers': modifiers,
      });
    }
    expect(
      keyMessage(
        const KeyUpEvent(
          physicalKey: PhysicalKeyboardKey.arrowLeft,
          logicalKey: LogicalKeyboardKey.arrowLeft,
          timeStamp: Duration.zero,
        ),
        modifiers: 0,
      ),
      {
        'type': 'key',
        'action': 'up',
        'key': 'ArrowLeft',
        'code': 'ArrowLeft',
        'keyCode': 37,
        'modifiers': 0,
      },
    );
  });

  test('presses count as double clicks only when close in time and place', () {
    final clicks = ClickCounter();
    int click(double x, double y, int ms) =>
        clicks.press('left', Offset(x, y), Duration(milliseconds: ms));
    expect(click(10, 10, 0), 1);
    expect(click(12, 11, 300), 2);
    expect(click(12, 11, 2000), 1);
    expect(click(40, 11, 2100), 1);
  });

  test('a button press and release name the button that changed', () {
    final mouse = MouseState();
    expect(
      mouse.event(
        const PointerDownEvent(buttons: kSecondaryButton),
        const Offset(5, 6),
        modifiers: 0,
      ),
      {
        'type': 'mouse',
        'action': 'down',
        'x': 5.0,
        'y': 6.0,
        'modifiers': 0,
        'button': 'right',
        'buttons': 2,
        'clickCount': 1,
      },
    );
    expect(
      mouse.event(const PointerUpEvent(), const Offset(5, 6), modifiers: 0),
      containsPair('button', 'right'),
    );
    expect(
      mouse.event(const PointerHoverEvent(), const Offset(7, 8), modifiers: 0),
      containsPair('button', 'none'),
    );
  });
}
