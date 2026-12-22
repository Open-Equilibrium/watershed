import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _box = find.byKey(const Key('command output'));
final _handle = find.byKey(const Key('command output height'));

String _lines(int count) =>
    [for (var line = 1; line <= count; line++) 'line $line'].join('\n');

void main() {
  setUp(readPlainMarkdown);

  Future<void> open(WidgetTester tester, String out) async {
    tester.view
      ..physicalSize = const Size(1600, 1200)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await showChat(
      tester,
      size: const Size(1600, 1200),
      transcript: [
        userMessage(1, 'Go'),
        command(2, 1, 'npm test', out: out),
      ],
      turns: [turnOf(1)],
    );
    await tap(tester, find.text('Worked'));
    await tap(tester, find.text('npm test'));
  }

  ScrollPosition position(WidgetTester tester) => tester
      .state<ScrollableState>(inside(_box, find.byType(Scrollable)))
      .position;

  testWidgets('long output opens at its end in a bounded box, which its '
      'handle resizes and a double click resets', (tester) async {
    await open(tester, _lines(400));
    expect(tester.getSize(_box).height, 320);
    expect(position(tester).pixels, position(tester).maxScrollExtent);

    await tester.drag(_handle, const Offset(0, -120));
    await tester.pumpAndSettle();
    expect(tester.getSize(_box).height, lessThan(240));
    await tester.drag(_handle, const Offset(0, 2000));
    await tester.pumpAndSettle();
    expect(tester.getSize(_box).height, 640);

    await tester.tap(_handle);
    await tester.pump(kDoubleTapMinTime);
    await tester.tap(_handle);
    await tester.pumpAndSettle();
    expect(tester.getSize(_box).height, 320);
  });

  testWidgets('the handle works from the keyboard and to a screen reader', (
    tester,
  ) async {
    await open(tester, _lines(400));
    Focus.of(tester.element(inside(_handle, find.byType(GestureDetector))))
        .requestFocus();
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(tester.getSize(_box).height, 336);
    await key(tester, LogicalKeyboardKey.home);
    expect(tester.getSize(_box).height, 16);
    await key(tester, LogicalKeyboardKey.end);
    expect(tester.getSize(_box).height, 640);
    await key(tester, LogicalKeyboardKey.enter);
    expect(tester.getSize(_box).height, 320);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Resize command output')),
      matchesSemantics(
        label: 'Resize command output',
        value: '320',
        increasedValue: '336',
        decreasedValue: '304',
        isSlider: true,
        isFocusable: true,
        isFocused: true,
        hasIncreaseAction: true,
        hasDecreaseAction: true,
        hasFocusAction: true,
      ),
    );
  });

  testWidgets('short output takes its own height, and of a very long one '
      'only the end shows', (tester) async {
    await open(tester, _lines(2));
    expect(tester.getSize(_box).height, lessThan(60));
    expectNone(find.text('Earlier output not shown'));

    await open(tester, 'first\n${'${'x' * 99}\n' * 700}last');
    expectOne(find.text('Earlier output not shown'));
    expectOne(find.textContaining('last'));
    expectNone(find.textContaining('first'));
  });
}
