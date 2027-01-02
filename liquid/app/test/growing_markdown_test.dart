import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/highlight.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/chat_code.dart';
import 'package:liquid/src/workspace/growing_code.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgePasted _line(String text, [BridgeTextStyle style = .paragraph]) =>
    BridgePasted(
      kind: .paragraph,
      paragraph: BridgeParagraph(
        id: '',
        style: style,
        indent: 0,
        runs: [BridgeRun(text: text, marks: const [])],
      ),
      language: '',
      text: '',
    );

class _Scripted(final List<List<BridgeMarkdownPatch>> steps)
    extends Fake
    implements BridgeGrowingMarkdown {
  @override
  List<BridgeMarkdownPatch> add({required String piece}) => steps.removeAt(0);

  @override
  void dispose() {}
}

void main() {
  final reply = ValueNotifier((text: '', ended: false));

  setUp(() {
    final grow = ChatMarkdown.grow;
    addTearDown(() => ChatMarkdown.grow = grow);
    ChatMarkdown.read = (text) {
      return [
        for (final line in plainMarkdown(text, true))
          if (line.kind != .paragraph ||
              line.paragraph.runs.first.text.isNotEmpty)
            line,
      ];
    };
  });

  Future<void> show(
    WidgetTester tester,
    String text, {
    bool ended = false,
  }) async {
    reply.value = (text: text, ended: ended);
    if (find.byType(MarkdownView).evaluate().isNotEmpty) {
      await tester.pumpAndSettle();
      return;
    }
    await pumpApp(
      tester,
      Scaffold(
        body: SingleChildScrollView(
          reverse: true,
          child: ValueListenableBuilder(
            valueListenable: reply,
            builder: (_, reply, _) => MarkdownView(
              text: reply.text,
              chat: true,
              runnable: reply.ended,
            ),
          ),
        ),
      ),
    );
  }

  test('long lines skip colours but carry block comments', () {
    final long = 'x ' * 1024;
    final css = CodeLexer.of('css')!;
    final open = css.line('$long/*', CodeLexer.none);
    expect(css.line('inside', open.open).runs.single.tone, CodeTone.comment);
    expect(css.after('*/$long"/*"', open.open), CodeLexer.none);
    final languages =
        'bash c cpp csharp css dart go html java javascript json '
        'kotlin markdown python ruby rust sql swift toml typescript yaml';
    final coloured = [
      for (final language in languages.split(' '))
        if (CodeLexer.of(language)!
            .line('# 42 "a" $long', CodeLexer.none)
            .runs
            .isNotEmpty)
          language,
    ];
    expect(coloured, isEmpty);
    expect(open.runs, isEmpty);
  });

  testWidgets('a table over budget stays readable in chat', (tester) async {
    ChatMarkdown.read = (text) => chatMarkdown(text: text);
    final source = '${'|h' * 32}\n${'|-' * 32}\n${'|x\n' * 128}';
    await show(tester, source);
    expectNone(find.byType(Table));
    expectOne(find.text(source.trimRight(), findRichText: true));
  });

  testWidgets('a patch inside a growing reply counts its later numbers and '
      'tasks again', (tester) async {
    ChatMarkdown.read = (_) => [
      _line('one', .numbered),
      _line('plain'),
      _line('last', .numbered),
    ];
    await show(tester, 'a');
    expect(find.text('1.'), findsNWidgets(2));
    ChatMarkdown.grow = () => _Scripted([
      [BridgeMarkdownPatch(at: 0, removed: 0, blocks: ChatMarkdown.read(''))],
      [
        BridgeMarkdownPatch(
          at: 1,
          removed: 1,
          blocks: [_line('two', .numbered)],
        ),
        BridgeMarkdownPatch(at: 3, removed: 0, blocks: [_line('end', .bullet)]),
      ],
    ]);
    await show(tester, 'ab');
    await show(tester, 'abc');
    for (final label in ['1.', '2.', '3.', '•', 'two', 'end']) {
      expectOne(find.text(label));
    }
    expectNone(find.text('plain'));
  });

  testWidgets('the fence that closes with the last piece of a reply makes its '
      'code a diagram', (tester) async {
    const open = '```mermaid\nflowchart LR';
    await show(tester, open);
    await show(tester, '$open\n  A --> B');
    expectNone(find.byType(ChatDiagram));
    await show(tester, '$open\n  A --> B\n```', ended: true);
    expectOne(find.byType(ChatDiagram));
    DiagramPage.shared.close();
  });

  final lines = [for (var n = 1; n <= 150; n++) 'let a$n = 1;'].join('\n');

  testWidgets('a long code block takes its colors from its first line on, '
      'while it grows and when that line changes', (tester) async {
    String toned(CodeTone tone) {
      final color = codeColour(
        tester.element(find.byType(MarkdownView)).ws,
        tone,
      );
      final found = StringBuffer();
      final texts = find.descendant(
        of: find.byType(GrowingCode),
        matching: find.byType(RichText),
      );
      for (final shown in tester.widgetList<RichText>(texts)) {
        shown.text.visitChildren((span) {
          if (span is TextSpan && span.style?.color == color) {
            found.writeln(span.text);
          }
          return true;
        });
      }
      return '$found';
    }

    const fence = '```javascript\n';
    await show(tester, '$fence/* open\n$lines');
    expect(toned(.comment), contains('let a150 = 1;'));
    await show(tester, '$fence/* open\n$lines\n*/\nlet b = 1;');
    expect(toned(.comment), contains('let a150 = 1;'));
    expect(toned(.keyword).trim(), 'let');
    await show(tester, '$fence// open\n$lines\n');
    expect(toned(.comment).trim(), '// open');
    expect('let'.allMatches(toned(.keyword)), hasLength(150));
  });

  Future<String?> copyCode(WidgetTester tester) async {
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
    Actions.invoke(
      tester.element(find.byType(GrowingCode)),
      CopySelectionTextIntent.copy,
    );
    await tester.pump();
    return copied;
  }

  testWidgets('triple click selects line 64 alone', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 3600));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await show(tester, '```javascript\n$lines');
    final code = tester.getRect(find.byType(GrowingCode));
    final at = code.topLeft + Offset(16, code.height / 150 * 63.5);
    for (var n = 0; n < 3; n++) {
      await tester.tapAt(at, kind: .mouse);
      await tester.pump(const Duration(milliseconds: 80));
    }
    expect(await copyCode(tester), 'let a64 = 1;\n');
  });

  testWidgets('a selection across a long code block keeps its text while new '
      'text moves it', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 2400));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await show(tester, '```javascript\n$lines');
    final code = tester.getRect(find.byType(GrowingCode));
    Offset at(int line) =>
        code.topLeft + Offset(1, code.height / 150 * (line - 0.5));
    final drag = await tester.startGesture(at(60), kind: .mouse);
    await tester.pump();
    await drag.moveTo(at(70));
    await tester.pump();
    await drag.up();
    await tester.pump();
    for (var line = 151; line < 250; line++) {
      await show(tester, '${reply.value.text}\nlet a$line = 1;');
    }
    expect(tester.getTopLeft(find.byType(GrowingCode)).dy, lessThan(code.top));
    expect(
      await copyCode(tester),
      '${lines.split('\n').sublist(59, 69).join('\n')}\n',
    );
  });
}
