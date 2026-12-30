import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/command_output.dart';
import 'package:liquid/src/theme/theme.dart';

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
    await key(tester, .arrowDown);
    expect(tester.getSize(_box).height, 336);
    await key(tester, .home);
    expect(tester.getSize(_box).height, 16);
    await key(tester, .end);
    expect(tester.getSize(_box).height, 640);
    await key(tester, .enter);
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

  int counted(ChatBench bench, String call) =>
      bench.session.calls.where((made) => made == call).length;

  testWidgets('an open running command follows its output in the terminal '
      'colors, and a closed one asks for none', (tester) async {
    final bench = await openLive(tester);
    expect(counted(bench, 'output 2'), 0);
    final row = find.textContaining('npm test').first;
    await tap(tester, row);
    expect(counted(bench, 'output 2'), 1);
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
    final shown = tester.widget<RichText>(
      find.descendant(
        of: _box,
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is RichText && widget.text.toPlainText() == 'ok fail end',
        ),
      ),
    );
    final styles = <String, TextStyle?>{};
    shown.text.visitChildren((span) {
      if (span is TextSpan && span.text != null) {
        styles[span.text!] = span.style;
      }
      return true;
    });
    final ws = tester.element(_box).ws;
    expect(styles['fail']!.color, ws.danger);
    expect(styles['fail']!.fontWeight, FontWeight.w600);
    expect(styles['end']!.color, const Color(0xFF1F2328));

    await emit(bench, _lines(400));
    expect(position(tester).pixels, position(tester).maxScrollExtent);
    await emit(bench, _lines(600));
    expect(position(tester).pixels, position(tester).maxScrollExtent);

    await tap(tester, row);
    expect(counted(bench, 'output stop 2'), 1);

    await tap(tester, row);
    bench.session.commandOutputs[2]!.addError('gone');
    await tester.pumpAndSettle();
    expectOne(find.text("Couldn't load output: gone"));
  });
}
