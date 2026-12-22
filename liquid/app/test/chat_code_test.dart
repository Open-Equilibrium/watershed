import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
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
      chatItem(
        item(2, BridgeItemKind.assistantMessage, ended: !streaming),
        1,
        reply,
      ),
    ],
    turns: [if (streaming) runningTurn(1) else turnOf(1)],
  );

  testWidgets('a code block copies its code and switches its line wrap', (
    tester,
  ) async {
    await show(tester, '```dart\n${'final x = 1; ' * 60}\n```');
    final code = find.textContaining('final x = 1;');
    final wrapped = tester.getSize(code);
    await tap(tester, find.byTooltip('Disable line wrap'));
    expect(tester.getSize(code).height, lessThan(wrapped.height));
    await tap(tester, find.byTooltip('Wrap lines'));
    expect(tester.getSize(code), wrapped);

    await tester.tap(find.byTooltip('Copy code'));
    await tester.pump();
    expect(copied.single, startsWith('final x = 1; '));
    expectOne(find.byTooltip('Copied'));
    await tester.pump(const Duration(seconds: 2));
    expectOne(find.byTooltip('Copy code'));
  });

  testWidgets('a finished one-line shell command runs in the thread’s terminal '
      'once it is clicked', (tester) async {
    final chat = await show(tester, 'Try:\n```sh\nnpm test\n```');
    expect(chat.actions.where((call) => call.contains('terminal')), isEmpty);
    await tap(tester, _run);
    chat.session.emitTerminal(
      'term-1',
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
        text: r'$ ',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      chat.actions,
      containsAllInOrder([
        startsWith('terminal open term-1'),
        r'terminal write term-1 "npm test\r"',
      ]),
    );
  });

  testWidgets('a command never goes into a terminal the host already holds, '
      'and runs nowhere when that is unknown', (tester) async {
    Iterable<String> touched(FakeSession session) => session.calls.where(
      (call) => RegExp('^terminal (open|write)').hasMatch(call),
    );
    void prompts(FakeSession session, String terminal) => session.emitTerminal(
      terminal,
      const BridgeTerminalEvent(
        kind: BridgeTerminalKind.snapshot,
        text: r'prod$ ',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    final chat = await showTwoThreads(
      tester,
      transcript: [userMessage(1, 'Go'), reply(1, '```sh\nnpm test\n```')],
    );
    final session = chat.session..hostTerminals = ['term-1', 'setup-1'];
    for (final terminal in ['term-2', 'term-3']) {
      await tap(tester, _run);
      prompts(session, 'term-1');
      prompts(session, terminal);
      await tester.pumpAndSettle();
    }
    expect(session.calls, isNot(contains(startsWith('terminal open term-1'))));
    expect(session.calls.where((call) => call.startsWith('terminal write')), [
      r'terminal write term-2 "npm test\r"',
      r'terminal write term-3 "npm test\r"',
    ]);

    session.calls.clear();
    session.terminalsError = 'offline';
    await tap(tester, _run);
    expectOne(find.text('The command did not run: offline'));
    session.terminalsError = null;
    final listed = session.gates['terminals'] = Completer<void>();
    await tap(tester, _run);
    final other = FakeSession(id: 'thread-2');
    await chat.pick('Add tests', other);
    listed.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('The command did not run: its thread was closed.'));
    expect(touched(session), isEmpty);
    expect(touched(other), isEmpty);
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
      await pumpUntil(tester, () => written.isNotEmpty);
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

  testWidgets('a copy the clipboard refuses says so', (tester) async {
    writeClipboard = (_) async =>
        throw PlatformException(code: 'unwritten', message: 'No clipboard.');
    for (final copy in [
      () => tap(tester, find.byTooltip('Copy code')),
      () async {
        await tap(tester, _table);
        await tap(tester, find.text('Copy as CSV'));
      },
    ]) {
      await show(tester, '```sh\nls\n```\n\n| A |\n| --- |\n| 1 |');
      await copy();
      expectOne(find.text('Could not copy: No clipboard.'));
      expectNone(find.byTooltip('Copied'));
    }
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
        contains(
          '>${const HtmlEscape(HtmlEscapeMode.attribute).convert(copied)}</td>',
        ),
      );
    }
  });
}
