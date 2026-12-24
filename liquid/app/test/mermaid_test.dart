import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_file.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/agent/image_viewer.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/keep_download.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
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
  });

  testDiagrams('a fence that never closed stays code in a finished message', (
    tester,
  ) async {
    await show(tester, '${_fenced(_flow)}\n\n```mermaid\n${_flow}2');
    await say(tester, pages.single, _drawn());
    expect(pages.single.asked, hasLength(1));
    expectOne(find.textContaining('needle]2', findRichText: true));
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
    final ended = BrowserDownloads.ended.first;
    await tester.runAsync(() async {
      tester
          .widget<ImageViewer>(find.byType(ImageViewer))
          .images()
          .single
          .onDownload!();
      final end = await ended;
      expect((end as BrowserSaved).path, '/Downloads/Mermaid diagram.png');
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

  testDiagrams('a diagram that cannot be drawn keeps its code and says why', (
    tester,
  ) async {
    await show(tester, _fenced(_flow));
    await say(tester, pages.single, {'type': 'failed', 'message': 'Line 2'});
    expectOne(find.text('Unable to render diagram: Line 2'));
    expectOne(_code);
    expectNone(find.text('Retry'));
  });

  testDiagrams('a diagram that gave no picture keeps its code and is drawn by '
      'a new page on Retry', (tester) async {
    await show(tester, _fenced(_flow));
    await say(tester, pages.single, {
      'type': 'failed',
      'message': 'The diagram gave no picture.',
      'again': true,
    });
    expectOne(find.textContaining('The diagram gave no picture.'));
    expectOne(_code);
    expect(pages.single.closed, isTrue);
    await tap(tester, find.text('Retry'));
    await say(tester, pages.last, {..._drawn(), 'image': ''});
    expectNone(_diagram);
    expectOne(_code);
    await tap(tester, find.text('Retry'));
    await say(tester, pages.last, _drawn());
    expectOne(_diagram);
  });

  testDiagrams('a page that stops is opened again on Retry', (tester) async {
    await show(tester, _fenced(_flow));
    pages.single.gone('');
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        'Unable to render diagram: The diagram renderer failed to load.',
      ),
    );
    expect(pages.single.closed, isTrue);
    await tap(tester, find.text('Retry'));
    await say(tester, pages.last, _drawn());
    expect(pages, hasLength(2));
    expectOne(_diagram);
  });

  testDiagrams(
    'a page that stops while it rests or tells too much is replaced',
    (tester) async {
      await show(tester, _fenced(_flow));
      await say(tester, pages.single, _drawn());
      pages.single.gone('');
      expect(pages.single.closed, isTrue);

      await show(tester, _fenced('${_flow}2'));
      pages.last.gone('preview-too-large');
      await tester.pumpAndSettle();
      expect(pages, hasLength(2));
      expect(pages.last.closed, isTrue);
      expectOne(find.textContaining('The diagram is too large to show.'));
      expectNone(find.text('Retry'));
    },
  );

  testDiagrams('a diagram that failed for now is asked for anew where it is '
      'shown again', (tester) async {
    await show(tester, _fenced(_flow));
    pages.single.gone('');
    await tester.pumpAndSettle();
    await show(tester, _fenced(_flow));
    await say(tester, pages.last, _drawn());
    expect(pages, hasLength(2));
    expectOne(_diagram);
  });

  testDiagrams('a picture without a size is a failure', (tester) async {
    await show(tester, _fenced(_flow));
    await say(tester, pages.single, _drawn(width: 0));
    expectOne(find.textContaining('Unable to render diagram: '));
    expectOne(_code);
  });

  testDiagrams('a diagram nobody waits for any more is not drawn', (
    tester,
  ) async {
    for (final text in [
      '${_fenced('${_flow}1')}\n\n${_fenced('${_flow}2')}',
      _fenced('${_flow}3'),
    ]) {
      await pumpApp(
        tester,
        Scaffold(body: MarkdownView(text: text, chat: true)),
      );
    }
    final page = pages.single;
    await say(tester, page, _drawn());
    await say(tester, page, _drawn());
    expect(
      [for (final wish in page.asked) wish['source']],
      ['${_flow}1', '${_flow}3'],
    );
    expectOne(_diagram);
  });

  testDiagrams('a drawing nobody waits for any more ends with its page and is '
      'asked for anew where it is shown again', (tester) async {
    await show(tester, _fenced(_flow));
    expect(pages.single.asked, hasLength(1));
    await show(tester, 'No diagram');
    expect(pages.single.closed, isTrue);
    await show(tester, _fenced(_flow));
    await say(tester, pages.last, _drawn());
    expect(pages, hasLength(2));
    expectOne(_diagram);
  });

  testDiagrams('a width that changes before the first drawing is ready is the '
      'one that is shown', (tester) async {
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.binding.setSurfaceSize(const Size(900, 600));
    final session = FakeSession()..files['plan.mmd'] = _flow;
    await openFile(tester, session, 'plan.mmd');
    final page = pages.single;
    final wide = page.asked.single['room']! as double;
    for (final width in [700.0, 600.0]) {
      await tester.binding.setSurfaceSize(Size(width, 600));
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pump(const Duration(milliseconds: 200));
    await say(tester, page, _drawn(width: wide, natural: 2000));
    expect(page.asked, hasLength(2));
    final narrow = page.asked.last['room']! as double;
    expect(narrow, wide - 300);
    await say(tester, page, _drawn(width: narrow, natural: 2000));
    expect(tester.getSize(_diagram).width, narrow);
    expect(page.asked, hasLength(2));
  });

  testDiagrams(
    'an enlargement that fails says so and is asked for again on the '
    'next click',
    (tester) async {
      await show(tester, _fenced(_flow));
      await say(tester, pages.single, _drawn());
      await tester.tap(_diagram);
      await tester.pump();
      pages.single.gone('');
      await tester.pumpAndSettle();
      expectOne(find.textContaining('Unable to render diagram: '));
      expectOne(_diagram);
      expectNone(find.byType(ImageViewer));

      await tester.tap(_diagram);
      await tester.pump();
      expectNone(find.textContaining('Unable to render diagram: '));
      expect(pages.last.asked.single, containsPair('large', true));
      await say(tester, pages.last, _drawn());
      expectOne(find.byType(ImageViewer));
      expect(pages, hasLength(2));
    },
  );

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

  testDiagrams('a diagram that never ends is stopped and the next one drawn', (
    tester,
  ) async {
    await show(tester, '${_fenced(_flow)}\n\n${_fenced('${_flow}2')}');
    await tester.pump(const Duration(seconds: 11));
    await tester.pump();
    expect(pages.first.closed, isTrue);
    expectOne(find.textContaining('took too long to draw'));
    await say(tester, pages.last, _drawn());
    expectOne(_diagram);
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

  testDiagrams('a formula in a label is drawn by Liquid and handed back', (
    tester,
  ) async {
    await show(tester, _fenced(_flow));
    pages.single.tell({
      'type': 'formulas',
      'wanted': [
        {'key': '16:x^2', 'tex': 'x^2', 'size': 16},
        {'key': r'16:\nope{', 'tex': r'\nope{', 'size': 16},
      ],
    });
    await answer(
      tester,
      'The drawn formula',
      () => pages.single.asked.last.containsKey('formulas'),
    );
    final formulas = pages.single.asked.last['formulas']! as Map;
    final drawn = formulas['16:x^2']! as Map;
    expect(formulas, hasLength(1));
    expect(base64Decode(drawn['image'] as String).take(4), [137, 80, 78, 71]);
    expect(drawn['width'], inInclusiveRange(10, 30));
    await say(tester, pages.single, _drawn());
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

  testDiagrams('formulas have no longer than the page to be drawn', (
    tester,
  ) async {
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
    expectOne(find.textContaining('took too long to draw'));
    expect(pages.single.closed, isTrue);
  });

  for (final (lines, asked) in [(500000, 0), (49000, 1)]) {
    testDiagrams('a .mmd file with $lines blank lines is read at once', (
      tester,
    ) async {
      final session = FakeSession()
        ..files['plan.mmd'] = '$_flow${'\n' * lines}';
      final watch = Stopwatch()..start();
      await openFile(tester, session, 'plan.mmd');
      for (var build = 0; build < 20; build++) {
        tester.element(find.byType(DiagramFile)).markNeedsBuild();
        await tester.pump();
      }
      expect(watch.elapsed, lessThan(const Duration(seconds: 5)));
      expect(pages, hasLength(asked));
      for (final page in pages) {
        await say(tester, page, _drawn());
      }
    });
  }

  testDiagrams('a .mmd file shows its diagram or its source', (tester) async {
    final session = FakeSession()..files['plan.mmd'] = _flow;
    await openFile(tester, session, 'plan.mmd');
    await say(tester, pages.single, _drawn(width: 5000, natural: 6000));
    expect(
      tester.getSize(_diagram).width,
      tester.getSize(find.byType(DiagramFile)).width - 2 * WsMetrics.space7,
    );
    await tap(tester, find.byTooltip('Show Mermaid source'));
    expectOne(_code);
    await tap(tester, find.byTooltip('Show rendered diagram'));
    expectOne(_diagram);
  });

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
