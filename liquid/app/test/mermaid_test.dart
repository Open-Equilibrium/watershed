import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_file.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/downloads_folder.dart';
import 'package:liquid/src/workspace/paste.dart';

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

Map<String, Object?> _drawn({double width = 300, double natural = 300}) => {
  'type': 'drawn',
  'image': _dot,
  'width': width,
  'height': 100,
  'natural': natural,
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

  testDiagrams('a mermaid block shows its code while the agent writes it and '
      'its diagram once the fence closes', (tester) async {
    await show(tester, '```mermaid\n$_flow', streaming: true);
    expectOne(_code);
    expect(pages, isEmpty);

    await show(tester, _fenced(_flow), streaming: true);
    expect(pages.single.asked.single['source'], _flow);
    expect(pages.single.document, isNot(contains('unsafe-eval')));
    await say(tester, pages.single, _drawn());
    expect(tester.getSize(_diagram), const Size(300, 100));
    expectNone(find.byTooltip('Disable line wrap'));

    await tap(tester, find.byTooltip('Show code'));
    expectOne(_code);
    expectNone(_diagram);
    await tap(tester, find.byTooltip('Show diagram'));
    expectOne(_diagram);
    expect(pages.single.calls, hasLength(1));

    await tester.tap(_diagram);
    await tester.pump();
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

  testDiagrams('a width changed before the first picture is drawn anew', (
    tester,
  ) async {
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.binding.setSurfaceSize(const Size(900, 600));
    final session = FakeSession()..files['plan.mmd'] = _flow;
    await openFile(tester, session, 'plan.mmd');
    await tester.binding.setSurfaceSize(const Size(600, 600));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    await say(tester, pages.single, _drawn());
    expect(pages.single.asked, hasLength(2));
    await say(tester, pages.single, _drawn());
    await tap(tester, find.byTooltip('Show Mermaid source'));
    await tap(tester, find.byTooltip('Show rendered diagram'));
    expectOne(_diagram);
  });

  testDiagrams('a formula is handed back in logical pixels', (tester) async {
    await show(tester, _fenced(_flow));
    pages.single.tell({
      'type': 'formulas',
      'wanted': [
        {'key': 'x', 'tex': 'x^2', 'size': 16},
      ],
    });
    await answer(tester, 'The formula', () => pages.single.asked.length > 1);
    final formulas = pages.single.asked.last['formulas']! as Map;
    expect((formulas['x'] as Map)['width'], inInclusiveRange(10, 30));
    await say(tester, pages.single, _drawn());
    await tester.tap(_diagram);
    await tester.pump();
    pages.single.gone('');
    await tester.pumpAndSettle();
    await tester.tap(_diagram);
    await tester.pump();
    expect(pages.last.asked.single, containsPair('large', true));
    pages.last.gone('');
  });

  testDiagrams('a .mmd file with many blank lines is read at once', (
    tester,
  ) async {
    final session = FakeSession()..files['plan.mmd'] = '$_flow${'\n' * 49000}';
    final watch = Stopwatch()..start();
    await openFile(tester, session, 'plan.mmd');
    expect(watch.elapsed, lessThan(const Duration(seconds: 5)));
    await say(tester, pages.single, _drawn());
  });

  testDiagrams('copying gives the source and a click enlarges the diagram on '
      'the thread background', (tester) async {
    final write = writeClipboard;
    addTearDown(() => writeClipboard = write);
    String? copied;
    writeClipboard = (text) async => copied = text;
    await show(tester, _fenced(_flow));
    await say(tester, pages.single, _drawn());
    await tap(tester, find.byTooltip('Copy code'));
    expect(copied, _flow);

    await tester.tap(_diagram);
    await tester.pump();
    expect(pages.single.asked.last, containsPair('large', true));
    pages.single.tell(_drawn());
    await tester.pump();
    await tester.pump();
    expectOne(find.byType(ImageViewer));
    expectOne(find.text('Mermaid diagram'));
    final move = moveToDownloads;
    addTearDown(() => moveToDownloads = move);
    List<int>? saved;
    moveToDownloads = (file, name) async {
      saved = File(file).readAsBytesSync();
      return '/Downloads/$name';
    };
    final ended = Downloads.ended.first;
    await tester.runAsync(() async {
      tester
          .widget<ImageViewer>(find.byType(ImageViewer))
          .images()
          .single
          .onDownload!();
      final end = await ended;
      expect(end.path, '/Downloads/Mermaid diagram.png');
    });
    expect(saved, base64Decode(_dot));
    await tester.pump(const Duration(seconds: 2));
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

  testDiagrams('find in the thread opens the source that holds the match', (
    tester,
  ) async {
    final chat = await show(tester, 'First\n\n${_fenced(_flow)}');
    await say(tester, pages.single, _drawn());
    await chat.press(.keyF);
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'needle',
    );
    await tester.pumpAndSettle();
    expectOne(_code);
    expectNone(_diagram);
    await tap(tester, find.byTooltip('Show diagram'));
    expectOne(_diagram);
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
