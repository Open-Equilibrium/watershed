import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_kit.dart';

void main() {
  testWidgets('copy prose across styled text and paragraphs', (tester) async {
    final kit = CssKit(tester);
    await kit.show(
      el('main', 0, 0, [
        el('p', 1, 0, [
          'One ',
          el('span', 2, 1, ['two']),
        ]),
        el('p', 3, 0, ['Three']),
      ]),
      const [
        {'display': 'block', 'font-size': 10, 'line-height': 1},
        {'display': 'inline', 'font-size': 10, 'line-height': 1},
      ],
    );
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    Future<void> check(String? expected) async {
      copied = null;
      await tester.pump();
      await tester.sendKeyDownEvent(.controlLeft);
      await tester.sendKeyEvent(.keyC);
      await tester.sendKeyUpEvent(.controlLeft);
      expect(copied, expected);
    }

    final mouse = await tester.startGesture(
      const Offset(1, 45),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveTo(const Offset(65, 55));
    await mouse.up();
    await check('One two\nThree');
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tapAt(const Offset(31, 45), kind: .mouse);
    await tester.sendKeyUpEvent(.shiftLeft);
    await check('One');
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.arrowLeft);
    await tester.sendKeyUpEvent(.shiftLeft);
    await check('On');
    for (var i = 0; i < 2; i++) {
      await tester.tapAt(const Offset(55, 45), kind: .mouse);
    }
    await check('two');
    final finger = await tester.startGesture(const Offset(15, 45));
    await tester.pump(kLongPressTimeout);
    await finger.moveTo(const Offset(65, 55));
    await finger.up();
    await tester.pumpAndSettle();
    copied = null;
    await tester.tap(find.text('Copy'));
    expect(copied, 'One two\nThree');
  });

  testWidgets('only a copy command can export selectable App text', (
    tester,
  ) async {
    final calls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method.startsWith('Clipboard.')) calls.add(call);
        return null;
      },
    );
    final kit = CssKit(tester);
    await kit.show(
      el('main', 0, 0, [
        el('p', 1, 0, ['One']),
        el('div', 2, 1, [
          'Skip',
          el('span', 3, 2, [' this']),
        ]),
        el('p', 4, 0, ['Two']),
      ]),
      const [
        {'display': 'block', 'font-size': 10, 'line-height': 1},
        {'display': 'block', 'user-select': 'none'},
        {'display': 'inline'},
      ],
    );
    final mouse = await tester.startGesture(const Offset(1, 45), kind: .mouse);
    await mouse.moveTo(const Offset(600, 400));
    await mouse.up();
    await tester.pump();
    await tester.sendKeyDownEvent(.controlLeft);
    for (final all in [false, true]) {
      if (all) await tester.sendKeyEvent(.keyA);
      expect(calls, isEmpty);
      await tester.sendKeyEvent(.keyC);
      expect(calls.single.method, 'Clipboard.setData');
      expect(calls.single.arguments, {'text': 'One\nTwo'});
      calls.clear();
    }
    await tester.sendKeyUpEvent(.controlLeft);
    expect(kit.workspace.sent.where((e) => e.$1 != 0), isEmpty);
  });

  testWidgets('a drag handler keeps its pointer and a button still acts', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(
      el('main', 0, 0, [
        el(
          'p',
          1,
          0,
          ['Drag me'],
          {
            'onPointerMove': {'handler': 1},
          },
        ),
        el(
          'button',
          2,
          0,
          ['Go'],
          {
            'onClick': {'handler': 2},
          },
        ),
      ]),
      const [
        {'display': 'block', 'font-size': 10, 'line-height': 1},
      ],
    );
    await tester.dragFrom(
      const Offset(5, 45),
      const Offset(45, 0),
      kind: .mouse,
    );
    await tester.tapAt(const Offset(5, 55), kind: .mouse);
    await tester.pump();
    expect(kit.events('onPointerMove'), isNotEmpty);
    expect(kit.events('onClick'), hasLength(1));
  });
}
