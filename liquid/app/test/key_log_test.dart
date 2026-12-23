import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/shortcuts/key_log.dart';

KeyDownEvent down(
  PhysicalKeyboardKey physical,
  LogicalKeyboardKey logical, [
  String? character,
]) => KeyDownEvent(
  physicalKey: physical,
  logicalKey: logical,
  character: character,
  timeStamp: .zero,
);

KeyUpEvent release(PhysicalKeyboardKey physical, LogicalKeyboardKey logical) =>
    KeyUpEvent(physicalKey: physical, logicalKey: logical, timeStamp: .zero);

KeyRepeatEvent repeat(
  PhysicalKeyboardKey physical,
  LogicalKeyboardKey logical,
) => KeyRepeatEvent(
  physicalKey: physical,
  logicalKey: logical,
  character: 'a',
  timeStamp: .zero,
);

void main() {
  final keyA = down(.keyA, .keyA, 'a');
  final ctrl = down(.controlLeft, .controlLeft);

  test('a typed key stays out of the log when a modifier is held after it', () {
    final log = KeyLog();
    String? logged(KeyEvent event, Set<LogicalKeyboardKey> pressed) =>
        log.line(event, pressed: pressed, focus: null);

    expect(logged(keyA, {.keyA}), isNull, reason: 'plain typing stays out');
    expect(
      logged(ctrl, {.keyA, .controlLeft}),
      contains('held [Control Left]'),
      reason: 'the modifier itself is logged, and A was not logged, so it is not listed as held',
    );
    expect(
      logged(repeat(.keyA, .keyA), {.keyA, .controlLeft}),
      isNull,
      reason: 'a repeat follows its key-down',
    );
    expect(
      logged(release(.keyA, .keyA), {.controlLeft}),
      isNull,
      reason: 'releasing A while Ctrl is held logs nothing',
    );
  });
}
