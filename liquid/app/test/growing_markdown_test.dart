import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/chat_code.dart';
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

  testWidgets('a selection reaches over every part of a long reply', (
    tester,
  ) async {
    String? selected;
    final text = [for (var n = 0; n < 80; n++) 'Line $n\n'].join();
    await pumpApp(
      tester,
      Scaffold(
        body: SingleChildScrollView(
          child: MarkdownView(
            text: text,
            chat: true,
            onCite: (cited) => selected = cited,
          ),
        ),
      ),
    );
    await tester.tapAt(
      tester.getTopLeft(find.byType(RichText).first) + const Offset(2, 2),
    );
    await tester.pump();
    tester
        .state<SelectableRegionState>(find.byType(SelectableRegion))
        .selectAll(.keyboard);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Cite'));
    expect(selected, [for (var n = 0; n < 80; n++) 'Line $n'].join());
  });
}
