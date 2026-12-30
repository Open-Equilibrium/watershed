import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/workspace/chat_table.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _run = find.byTooltip('Run in terminal');
final _table = find.byTooltip('Copy table');

void main() {
  late List<String> copied;

  setUp(() {
    readPlainMarkdown();
    copied = [];
    final write = writeClipboard;
    writeClipboard = (text) async => copied.add(text);
    addTearDown(() => writeClipboard = write);
  });

  Future<ChatBench> show(
    WidgetTester tester,
    String reply, {
    bool streaming = false,
  }) => showChat(
    tester,
    transcript: [
      userMessage(1, 'Go'),
      chatItem(item(2, .assistantMessage, ended: !streaming), 1, reply),
    ],
    turns: [if (streaming) runningTurn(1) else turnOf(1)],
  );

  testWidgets('each finished one-line shell command runs, once clicked, in a '
      'terminal opened for it', (tester) async {
    final chat = await show(tester, 'Try:\n```sh\nnpm test\n```');
    Iterable<String> terminals(String did) => chat.session.calls
        .where((call) => call.startsWith('terminal $did'))
        .map((call) => call.split(' ')[2]);
    expect(chat.actions.where((call) => call.contains('terminal')), isEmpty);
    for (var number = 1; number <= 5; number++) {
      await tap(tester, _run);
      expectOne(find.text('Terminal $number'));
      final opened = terminals('open').last;
      expect(opened, matches('^term-$number-[0-9a-f]{8}(-[0-9a-f]{4}){3}-'));
      expect(terminals('write'), isNot(contains(opened)));
      for (final terminal in ['term-1', opened]) {
        chat.session.emitTerminal(
          terminal,
          const BridgeTerminalEvent(
            kind: .snapshot,
            text: r'$ ',
            status: '',
            hasRunningSubprocess: false,
          ),
        );
      }
      await tester.pumpAndSettle();
      expect(chat.actions.last, 'terminal write $opened "npm test\\r"');
    }
    expect(terminals('write').toSet(), hasLength(5));
  });

  testWidgets('only a whole, visible, single shell command can run', (
    tester,
  ) async {
    for (final (reply, streaming) in [
      ('```dart\nnpm test\n```', false),
      ('```sh\ncd app\nnpm test\n```', false),
      ('```sh\nnpm test \\\n```', false),
      ('```sh\nnpm \u202etset\n```', false),
      ('```sh\nnpm te', false),
      ('```sh\nnpm test\n```', true),
    ]) {
      await show(tester, reply, streaming: streaming);
      expect(_run, findsNothing, reason: reply);
    }
  });

  testWidgets('a code block copies its code after its wrap is switched', (
    tester,
  ) async {
    await show(tester, '```dart\nfinal x = 1;\n```');
    await tap(tester, find.byTooltip('Disable line wrap'));
    await tester.tap(find.byTooltip('Copy code'));
    await tester.pump();
    expect(copied.single, startsWith('final x = 1;'));
    await tester.pump(const Duration(seconds: 2));

    writeClipboard = (_) async => throw PlatformException(code: 'unwritten');
    await tap(tester, find.byTooltip('Copy code'));
    expectNone(find.byTooltip('Copied'));
  });

  testWidgets('a table copies as Markdown and CSV', (tester) async {
    await show(tester, '| Name | Note |\n| --- | --- |\n| A | x, "y" |');
    for (final (entry, text) in [
      ('Copy as Markdown', '| Name | Note |\n| --- | --- |\n| A | x, "y" |'),
      ('Copy as CSV', 'Name,Note\nA,"x, ""y"""'),
    ]) {
      copied.clear();
      await tap(tester, _table);
      await tester.tap(find.text(entry));
      await tester.pump();
      expect(copied, [text]);
      expectOne(find.byTooltip('Copied'));
      await tester.pump(const Duration(seconds: 2));
    }
  });

  testWidgets('a table copies as HTML, for chat apps and as a picture', (
    tester,
  ) async {
    final written = <Map<Object?, Object?>>[];
    const channel = MethodChannel('liquid/clipboard');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
      call,
    ) async {
      written.add(call.arguments as Map<Object?, Object?>);
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        null,
      ),
    );
    await show(tester, '| Name | N |\n| --- | --- |\n| 木 & co | 1 |');
    Future<Map<Object?, Object?>> copy(String entry) async {
      await tap(tester, _table);
      await tester.tap(find.text(entry));
      await tester.pump();
      await answer(tester, 'The copy', () => written.isNotEmpty);
      await tester.pump(const Duration(seconds: 2));
      return written.removeLast();
    }

    final html = await copy('Copy as HTML');
    expect(html['text'], contains('>木 &amp; co</td>'));
    expect(html['html'], '<meta charset="utf-8">${html['text']}');
    final chat = await copy('Copy for chat apps');
    expect(chat['text'], '```\nName     N\n-------  -\n木 & co  1\n```');
    expect(chat['html'], contains('<pre>Name     N\n'));
    final picture = await copy('Copy as PNG');
    expect((picture['image']! as Uint8List).sublist(1, 4), 'PNG'.codeUnits);
  });

  test('a cell a spreadsheet would calculate is copied as text', () {
    for (final (cell, copied) in [
      ('=HYPERLINK("a")', '\'=HYPERLINK("a")'),
      ('+cmd|x', "'+cmd|x"),
      ('-A1', "'-A1"),
      ('@SUM(A1)', "'@SUM(A1)"),
      ('\t=A1', "'\t=A1"),
      ('＝A1', "'＝A1"),
      ('-5', '-5'),
      ('+1,234.5', '+1,234.5'),
      ('-3.2e-4', '-3.2e-4'),
      ('-12 %', '-12 %'),
      ('-', '-'),
      ('--', '--'),
      ('a=b', 'a=b'),
    ]) {
      final csv = tableAsCsv([
        [cell],
      ]);
      expect(
        csv.startsWith('"')
            ? csv.substring(1, csv.length - 1).replaceAll('""', '"')
            : csv,
        copied,
      );
      expect(
        tableAsHtml([
          ['N'],
          [cell],
        ]),
        contains('>${const HtmlEscape(.attribute).convert(copied)}</td>'),
      );
    }
  });
}
