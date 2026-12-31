import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_file.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/workspace/print_html.dart';
import 'package:liquid/src/workspace/print_pictures.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'preview_kit.dart';

const _flow = 'flowchart LR\n  A[Client] --> B[needle]';
const _dot =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
final _code = find.textContaining('flowchart LR', findRichText: true);
final _diagram = find.bySemanticsLabel('Expand diagram');

String _fenced(String source) => '```mermaid\n$source\n```';

Map<String, Object?> _drawn({double width = 300}) => {
  'type': 'drawn',
  'image': _dot,
  'width': width,
  'height': 100,
  'natural': 300.0,
  'fixed': false,
};

extension on FakePage {
  List<Map<String, Object?>> get asked => [
    for (final call in calls)
      (jsonDecode(call.substring(5)) as List).single as Map<String, Object?>,
  ];
}

void main() {
  late List<FakePage> pages;

  setUp(() {
    readPlainMarkdown();
    pages = fakePages();
    renderMermaid.value = true;
    DiagramPage.shared = DiagramPage();
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMessageHandler('flutter/assets', (message) async {
      final name = utf8.decode(Uint8List.sublistView(message!));
      if (name == 'assets/previews/pele.js') {
        return ByteData.sublistView(utf8.encode('const pele = 1;'));
      }
      final file = File('build/unit_test_assets/$name');
      return file.existsSync()
          ? ByteData.sublistView(file.readAsBytesSync())
          : null;
    });
    addTearDown(() => messenger.setMockMessageHandler('flutter/assets', null));
  });

  void testDiagrams(String name, Future<void> Function(WidgetTester) body) =>
      testWidgets(name, (tester) async {
        await body(tester);
        DiagramPage.shared.close();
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

  testDiagrams(
    'a printable diagram uses the sealed image without a source notice',
    (tester) async {
      final html = PrintHtml();
      final ready = html.code(_flow, 'mermaid');
      await tester.pump();
      expect(pages.single.asked.single['source'], _flow);
      await say(tester, pages.single, _drawn());
      await ready;
      final page = await html.finish('Page', const PrintSettings(), []).join();
      expect(page, contains('data:image/png;base64,$_dot'));
      expect(page, isNot(contains('Source below')));
      expect(page, isNot(contains('flowchart LR')));
    },
  );

  testDiagrams('a mermaid block shows its code while the agent writes it and '
      'its diagram once the fence closes', (tester) async {
    await show(tester, '```mermaid\n$_flow', streaming: true);
    expectOne(_code);
    expect(pages, isEmpty);

    await show(tester, _fenced(_flow), streaming: true);
    expect(pages.single.asked.single['source'], _flow);
    expect(pages.single.document, isNot(contains('unsafe-eval')));
    await say(tester, pages.single, _drawn());
    expectOne(_diagram);
    expectNone(find.byTooltip('Disable line wrap'));

    await tap(tester, find.byTooltip('Show code'));
    expectOne(_code);
    expectNone(_diagram);
    await tap(tester, find.byTooltip('Show diagram'));
    expectOne(_diagram);

    await tapAndPump(tester, _diagram);
    expect(pages.single.asked.last, containsPair('large', true));
    pages.single.tell(_drawn());
    await tester.pump();
    await tester.pump();
    pages.single.gone('');
    expect(pages.single.closed, isTrue);
  });

  testDiagrams('a stopped page is replaced on Retry and a picture without a '
      'size is a failure', (tester) async {
    await show(tester, _fenced(_flow));
    pages.single.gone('');
    await tester.pumpAndSettle();
    expect(pages.single.closed, isTrue);
    await tap(tester, find.text('Retry'));
    expect(pages, hasLength(2));
    await say(tester, pages.last, _drawn(width: 0));
    expectOne(find.textContaining('Unable to render diagram: '));
  });

  testDiagrams('a page that takes too long or is no longer waited for is '
      'closed', (tester) async {
    await show(tester, _fenced(_flow));
    await tester.pump(const Duration(seconds: 6));
    pages.single.tell({
      'type': 'formulas',
      'wanted': [
        {'key': 'x', 'tex': 'x', 'size': 16},
      ],
    });
    await tester.pump(const Duration(seconds: 5));
    await tester.pump();
    expect(pages.single.closed, isTrue);
    await show(tester, _fenced(_flow));
    expect(pages, hasLength(2));
    await show(tester, 'No diagram');
    expect(pages.last.closed, isTrue);
    await show(tester, '${_fenced('${_flow}3')}\n\n${_fenced('${_flow}4')}');
    await show(tester, 'No diagram');
    expect(pages, hasLength(3));
  });

  testDiagrams('twenty diagrams take turns in one page, which rests once all '
      'are drawn', (tester) async {
    await show(
      tester,
      [for (var n = 0; n < 20; n++) _fenced('$_flow$n')].join('\n\n'),
    );
    final page = pages.single;
    for (var n = 1; n <= 20; n++) {
      expect(page.asked, hasLength(n));
      page.tell(_drawn());
      await tester.pump();
      await tester.pump();
    }
    expect(page.closed, isFalse);
    await tester.pump(const Duration(seconds: 31));
    expect(page.closed, isTrue);
    expect(pages, hasLength(1));
  });

  testDiagrams('text selected across a diagram holds its source', (
    tester,
  ) async {
    await show(tester, 'Before\n\n${_fenced(_flow)}\n\nAfter');
    await say(tester, pages.single, _drawn());
    final area = tester.state<SelectionAreaState>(
      find.ancestor(of: _diagram, matching: find.byType(SelectionArea)),
    );
    area.selectableRegion.selectAll(.keyboard);
    await tester.pump();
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
    area.selectableRegion.contextMenuButtonItems
        .firstWhere((item) => item.type == .copy)
        .onPressed!();
    await tester.pump();
    expect(
      copied,
      allOf(contains('Before'), contains(_flow), contains('After')),
    );
  });

  const tenfold = '#1#1#1#1#1#1#1#1#1#1';
  final long = 'x' * 100;
  for (final (what, count, size, tex) in [
    ('too many', 65, 16.0, 'x'),
    ('one too large', 1, 3000.0, 'x'),
    ('too large together', 60, 250.0, 'x + y'),
    ('of too many parts together', 12, 16.0, '${'{}' * 450}x'),
    ('one too wide', 1, 16.0, long * 5),
    ('one nested too deep', 1, 16.0, '${r'\sqrt{' * 60}x${'}' * 60}'),
    ('one with a huge size', 1, 16.0, r'\left(\rule{0pt}{100000pt}\right)'),
    ('one with many accents', 1, 16.0, 'x${'\u0302' * 1200}'),
    ('one too long', 1, 16.0, 'x${' ' * 5000}'),
    (
      'one whose macros multiply',
      1,
      16.0,
      r'\newcommand{\a}[1]{'
          '$tenfold}'
          r'\a{\a{\a{\a{\a{\a{\a{\a{x}}}}}}}}',
    ),
  ]) {
    testDiagrams('formulas that are $what are not drawn', (tester) async {
      await show(tester, _fenced(_flow));
      pages.single.tell({
        'type': 'formulas',
        'wanted': [
          for (var n = 0; n < count; n++)
            {'key': '$n', 'tex': tex, 'size': size},
        ],
      });
      final refused = find.textContaining(
        'Its formulas are too large to show.',
      );
      await answer(
        tester,
        'The refusal or the drawn formulas',
        () => refused.evaluate().isNotEmpty || pages.single.asked.length > 1,
      );
      expectOne(refused);
      expect(pages.single.asked.single, isNot(contains('formulas')));
      expectOne(_code);
    });
  }

  for (final unsafe in [
    'A@{ "img": "//attacker.invalid/pixel.png" }',
    'A["<img src=//attacker.invalid/pixel.png>"]',
    '%%{init: {"theme": "base"}}%%',
    'style A fill:url(#a)',
    'click A "https://attacker.invalid"',
  ]) {
    testDiagrams('a .mmd file with $unsafe is not drawn', (tester) async {
      final session = FakeSession()
        ..files['plan.mermaid'] = 'flowchart LR\n$unsafe';
      await openFile(tester, session, 'plan.mermaid');
      expectOne(find.textContaining('Show Mermaid source to inspect it'));
      expect(pages, isEmpty);
    });
  }
}
