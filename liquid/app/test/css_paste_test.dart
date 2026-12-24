import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/render/render_clipboard.dart';

const _platform = SystemChannels.platform;

void _copied(WidgetTester tester, String text) {
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    _platform,
    (call) async => switch (call.method) {
      'Clipboard.getData' => {'text': text},
      'Clipboard.hasStrings' => {'value': true},
      _ => null,
    },
  );
}

void main() {
  testWidgets('a hidden render reaches no clipboard', (tester) async {
    _copied(tester, 'secret');
    final closed = MethodChannel(
      _platform.name,
      _platform.codec,
      WithoutClipboard(tester.binding.defaultBinaryMessenger),
    );
    expect(await closed.invokeMethod<Object?>('Clipboard.getData'), isNull);
    expect(await _platform.invokeMethod<Object?>('Clipboard.getData'), {
      'text': 'secret',
    });
  });
}
