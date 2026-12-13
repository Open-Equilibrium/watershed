import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/server_input.dart';

void main() {
  test('a key reaches the page by its DOM key, code, key code and text', () {
    expect(
      keyMessage(
        const KeyDownEvent(
          physicalKey: PhysicalKeyboardKey.keyA,
          logicalKey: LogicalKeyboardKey.keyA,
          character: 'A',
          timeStamp: Duration.zero,
        ),
        modifiers: 8,
      ),
      {
        'type': 'key',
        'action': 'down',
        'key': 'A',
        'code': 'KeyA',
        'keyCode': 65,
        'text': 'A',
        'modifiers': 8,
      },
    );
    expect(
      keyMessage(
        const KeyDownEvent(
          physicalKey: PhysicalKeyboardKey.enter,
          logicalKey: LogicalKeyboardKey.enter,
          character: '\r',
          timeStamp: Duration.zero,
        ),
        modifiers: 0,
      ),
      containsPair('text', '\r'),
    );
    final copy = keyMessage(
      const KeyDownEvent(
        physicalKey: PhysicalKeyboardKey.keyC,
        logicalKey: LogicalKeyboardKey.keyC,
        character: 'c',
        timeStamp: Duration.zero,
      ),
      modifiers: 4,
    );
    expect(copy, isNot(contains('text')));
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
    expect(clicks.press('left', const Offset(10, 10), Duration.zero), 1);
    expect(
      clicks.press(
        'left',
        const Offset(12, 11),
        const Duration(milliseconds: 300),
      ),
      2,
    );
    expect(
      clicks.press('left', const Offset(12, 11), const Duration(seconds: 2)),
      1,
    );
    expect(
      clicks.press(
        'left',
        const Offset(40, 11),
        const Duration(milliseconds: 2100),
      ),
      1,
    );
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
