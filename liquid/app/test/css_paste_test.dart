import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/render/render_clipboard.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'font-size': 10, 'line-height': 1};
const _platform = SystemChannels.platform;

Map<String, Object?> _on(Map<String, int> handlers) => {
  for (final MapEntry(:key, :value) in handlers.entries)
    key: {'handler': value},
};

Map<String, Object?> _sent(Object? event) =>
    (event! as Map<String, Object?>)['sent']! as Map<String, Object?>;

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

Future<void> _paste(WidgetTester tester) async {
  await tester.sendKeyDownEvent(.metaLeft);
  await tester.sendKeyEvent(.keyV);
  await tester.sendKeyUpEvent(.metaLeft);
  await tester.pump();
}

void main() {
  final mac = TargetPlatformVariant.only(.macOS);

  Future<CssKit> field(WidgetTester tester, Map<String, int> handlers) async {
    final kit = CssKit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('input', 1, 1, [], {'value': 'ab', ..._on(handlers)}),
      ]),
      [
        _block,
        {..._block, 'height': 20},
      ],
    );
    await tester.tap(find.byType(TextField));
    await tester.pump();
    return kit;
  }

  TextEditingController text(WidgetTester tester) =>
      tester.widget<TextField>(find.byType(TextField)).controller!;

  testWidgets(
    'an App hears the text of a paste before it lands',
    variant: mac,
    (tester) async {
      _copied(tester, 'new');
      final kit = await field(tester, {'onPaste': 5, 'onSelect': 6});
      text(tester).selection = const .collapsed(offset: 1);
      await tester.pump();
      expect(kit.events('onSelect').last, containsPair('from', 1));
      await _paste(tester);
      final heard = kit.events('onPaste').single;
      expect((heard['text'], heard['from'], heard['to']), ('new', 1, 1));
      kit.tell({
        'heard': _sent(heard)['seq'],
        'held': [_sent(heard)['seq']],
      });
      await tester.pump();
      expect(text(tester).text, 'ab');
      await _paste(tester);
      kit.tell({'heard': _sent(kit.events('onPaste').last)['seq']});
      await tester.pumpAndSettle();
      expect(text(tester).text, 'anewb');
      await _paste(tester);
      _copied(tester, 'later');
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: 'anewXb',
          selection: .collapsed(offset: 5),
        ),
      );
      kit.tell({'heard': _sent(kit.events('onPaste').last)['seq']});
      await tester.pumpAndSettle();
      expect(text(tester).text, 'anewnewXb');
      expect(text(tester).selection, const TextSelection.collapsed(offset: 8));
    },
  );

  testWidgets('a paste is not told without a listener or beyond its limit', (
    tester,
  ) async {
    _copied(tester, 'x' * (maxPastedText + 1));
    final kit = await field(tester, {'onPaste': 5});
    await _paste(tester);
    expect(kit.events('onPaste'), isEmpty);
  }, variant: mac);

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
