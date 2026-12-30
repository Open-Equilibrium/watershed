import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/system_keys.dart';

import 'focus_kit.dart';

void main() {
  testWidgets('on Linux Ctrl+Q asks the window to close, F11 fills the screen '
      'and Ctrl+Y redoes text', (tester) async {
    const channel = MethodChannel('liquid/window');
    final calls = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call.method);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await pumpApp(
      tester,
      SystemKeys(
        child: Actions(
          actions: {
            RedoTextIntent: CallbackAction<RedoTextIntent>(
              onInvoke: (_) {
                calls.add('redo');
                return null;
              },
            ),
          },
          child: const Focus(autofocus: true, child: SizedBox.expand()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await chord(tester, .controlLeft, .keyQ);
    await key(tester, .f11);
    await chord(tester, .controlLeft, .keyY);
    expect(calls, ['close', 'fullScreen', 'redo']);
  }, variant: TargetPlatformVariant.only(.linux));
}
