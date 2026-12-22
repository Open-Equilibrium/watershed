import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/command_output.dart';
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

  testWidgets('short output takes its own height, and stored output shows as '
      'the bridge folds it', (tester) async {
    await open(tester, _lines(2));
    expect(tester.getSize(_box).height, lessThan(60));
    expectNone(find.text('Earlier output not shown'));

    StoredCommandOutput.read = (output) => BridgeCommandOutput(
      text: 'end of ${output.length}',
      styles: const [],
      firstLine: 0,
      truncated: true,
      running: false,
    );
    await open(tester, 'first\nlast');
    expectOne(find.text('Earlier output not shown'));
    expectOne(find.text('end of 10'));
  });

  Future<ChatBench> openLive(WidgetTester tester, {bool ended = false}) async {
    final bench = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(commandItem(2, 'npm test', ended: ended), 1, ''),
      ],
      turns: [if (ended) turnOf(1) else runningTurn(1)],
    );
    if (ended) {
      await tap(tester, find.text('Worked'));
      await tap(tester, find.textContaining('npm test'));
    } else {
      await tap(tester, find.byKey(const Key('tool group')));
    }
    return bench;
  }

  Future<void> emit(
    ChatBench bench,
    String text, {
    List<BridgeOutputStyle> styles = const [],
    int firstLine = 0,
    bool running = true,
  }) async {
    bench.session.commandOutputs[2]!.add(
      BridgeCommandOutput(
        text: text,
        styles: styles,
        firstLine: firstLine,
        truncated: firstLine > 0,
        running: running,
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
  });

  testWidgets('new lines leave the lines above as they are laid out', (
    tester,
  ) async {
    final bench = await openLive(tester);
    await tap(tester, find.textContaining('npm test').last);
    await emit(bench, _lines(300));
    final first = tester.renderObject(find.textContaining('line 1\n'));
    final all = _lines(400).split('\n');
    await emit(bench, all.skip(70).join('\n'), firstLine: 70);
    expectOne(find.text('Earlier output not shown'));
    expect(first.attached, isFalse);
    final kept = tester.renderObject(find.textContaining('line 200\n'));
    await emit(bench, all.skip(80).join('\n'), firstLine: 80);
    expect(tester.renderObject(find.textContaining('line 200\n')), same(kept));
  });

  testWidgets('a finished command shows its whole output, that it had none, '
      'or why it did not load', (tester) async {
    var bench = await openLive(tester, ended: true);
    await emit(bench, 'done\n', running: false);
    expectOne(find.text('done'));

    bench = await openLive(tester, ended: true);
    await emit(bench, '', running: false);
    expectOne(find.text('No output.'));

    bench = await openLive(tester, ended: true);
    bench.session.commandOutputs[2]!.addError('gone');
    await tester.pumpAndSettle();
    expectOne(find.text("Couldn't load output: gone"));
  });

  testWidgets('output that stops coming says so beside what came, and Retry '
      'or the next frame goes on', (tester) async {
    final bench = await openLive(tester);
    await tap(tester, find.textContaining('npm test').last);
    await emit(bench, 'line 1');
    final problem = find.text("Couldn't load output: T3 is reconnecting");
    bench.session.commandOutputs[2]!.addError('T3 is reconnecting');
    await tester.pumpAndSettle();
    expectOne(find.text('line 1'));
    expectOne(problem);
    await emit(bench, 'line 1\nline 2');
    expectNone(problem);

    final ended = bench.session.commandOutputs.remove(2)!
      ..addError('T3 is reconnecting');
    await ended.close();
    await tester.pumpAndSettle();
    expectOne(problem);
    await tap(tester, find.text('Retry'));
    expect(counted(bench, 'output 2'), 2);
    await emit(bench, 'line 1\nline 2\nline 3');
    expectNone(problem);
    expectOne(find.textContaining('line 3'));
  });
}
