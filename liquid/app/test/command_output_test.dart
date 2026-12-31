import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/command_output.dart';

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
    await tapTexts(tester, ['Worked', 'npm test']);
  }

  ScrollPosition position(WidgetTester tester) => tester
      .state<ScrollableState>(inside(_box, find.byType(Scrollable)))
      .position;

  testWidgets('the handle works from the keyboard and to a screen reader', (
    tester,
  ) async {
    await open(tester, _lines(400));
    Focus.of(tester.element(inside(_handle, find.byType(GestureDetector))))
        .requestFocus();
    await tester.pumpAndSettle();
    double height() => tester.getSize(_box).height;
    final initial = height();
    await key(tester, .arrowDown);
    final larger = height();
    expect(larger, greaterThan(initial));
    await key(tester, .home);
    expect(height(), inExclusiveRange(0, initial));
    await key(tester, .end);
    expect(height(), greaterThan(larger));
    await key(tester, .enter);
    expect(height(), initial);
    await key(tester, .arrowUp);
    final smaller = height();
    expect(smaller, lessThan(initial));
    await key(tester, .enter);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Resize command output')),
      matchesSemantics(
        label: 'Resize command output',
        value: initial.round().toString(),
        increasedValue: larger.round().toString(),
        decreasedValue: smaller.round().toString(),
        isSlider: true,
        isFocusable: true,
        isFocused: true,
        hasIncreaseAction: true,
        hasDecreaseAction: true,
        hasFocusAction: true,
      ),
    );
  });

  Future<ChatBench> openLive(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(commandItem(2, 'npm test', ended: false), 1, ''),
      ],
      turns: [runningTurn(1)],
    );
    await tap(tester, find.byKey(const Key('tool group')));
    return bench;
  }

  Future<void> emit(
    ChatBench bench,
    String text, {
    List<BridgeOutputStyle> styles = const [],
    int firstLine = 0,
  }) async {
    bench.session.commandOutputs[2]!.add(
      BridgeCommandOutput(
        text: text,
        styles: styles,
        firstLine: firstLine,
        truncated: firstLine > 0,
        running: true,
      ),
    );
    await bench.tester.pumpAndSettle();
  }

  testWidgets(
    'an open running command follows its output and a closed one asks for none',
    (tester) async {
      final bench = await openLive(tester);
      expect(bench.session.calls, isNot(contains('output 2')));
      final row = find.textContaining('npm test').first;
      await tap(tester, row);
      expect(bench.session.calls, contains('output 2'));
      expectOne(find.text('Loading output…'));

      await emit(bench, '');
      expectNone(find.text('Loading output…'));
      expectNone(find.text('No output.'));

      BridgeOutputStyle style(int start, {int? front, int? back}) =>
          BridgeOutputStyle(
            start: start,
            foreground: front,
            background: back,
            bold: front != null,
            dim: false,
            italic: false,
            underline: false,
            strike: false,
            inverse: false,
          );
      await emit(
        bench,
        'ok fail end',
        styles: [
          style(3, front: 1),
          style(7),
          style(8, front: 0xFFFFFFFF, back: 0xFFFFFFF0),
        ],
      );
      expectOne(find.text('ok fail end', findRichText: true));
      await emit(bench, _lines(400));
      expect(position(tester).pixels, position(tester).maxScrollExtent);
      await emit(bench, _lines(600));
      expect(position(tester).pixels, position(tester).maxScrollExtent);

      await tap(tester, row);
      expect(bench.session.calls, contains('output stop 2'));

      await tap(tester, row);
      bench.session.commandOutputs[2]!.addError('gone');
      await tester.pumpAndSettle();
      expectOne(find.textContaining('gone'));
    },
  );
}
