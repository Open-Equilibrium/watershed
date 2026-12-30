import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/notebook_html.dart';
import 'package:liquid/src/agent/notebook_preview.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0];

String notebookJson({int nbformat = 4, List<Object?>? cells}) => jsonEncode({
  'nbformat': nbformat,
  'metadata': {
    'language_info': {'name': 'python'},
  },
  'cells':
      cells ??
      [
        {
          'cell_type': 'markdown',
          'source': ['# Title\n', 'Text'],
        },
        {
          'cell_type': 'code',
          'source': 'print(1)',
          'outputs': [
            {
              'output_type': 'stream',
              'name': 'stdout',
              'text': ['1\n'],
            },
            {
              'output_type': 'display_data',
              'data': {
                'image/png': base64Encode(png),
                'text/plain': '<Figure>',
              },
            },
            {
              'output_type': 'execute_result',
              'data': {'text/html': '<b>x</b>', 'text/plain': 'x'},
            },
            {
              'output_type': 'error',
              'traceback': ['\u001b[31mValueError\u001b[0m: bad'],
            },
          ],
        },
      ],
});

void main() {
  test('a version 4 notebook reads as cells with their saved outputs', () {
    final notebook = readNotebook(notebookJson());
    expect(notebook.language, 'python');
    expect(notebook.cells.map((cell) => cell.kind), ['markdown', 'code']);
    expect(notebook.cells.first.source, '# Title\nText');
    final outputs = notebook.cells.last.outputs;
    expect(outputs[0].text, '1\n');
    expect(outputs[1].image, png);
    expect(outputs[2].html, '<b>x</b>');
    expect(outputs[3].text, 'ValueError: bad');
  });

  test('a notebook the preview cannot show says why', () {
    expect(
      () => readNotebook(notebookJson(nbformat: 3)),
      throwsA(
        isA<NotebookError>().having(
          (error) => error.message,
          'message',
          'Preview supports version 4 notebooks with up to 500 cells.',
        ),
      ),
    );
    expect(
      () => readNotebook(
        notebookJson(
          cells: [
            {'cell_type': 'raw', 'source': ''},
            for (var i = 0; i < 500; i++) {'cell_type': 'raw', 'source': ''},
          ],
        ),
      ),
      throwsA(isA<NotebookError>()),
    );
    expect(
      () => readNotebook(
        notebookJson(
          cells: [
            {
              'cell_type': 'code',
              'source': '',
              'outputs': [
                for (var i = 0; i < 101; i++)
                  {
                    'output_type': 'stream',
                    'name': i.isEven ? 'stdout' : 'stderr',
                    'text': 'x',
                  },
              ],
            },
          ],
        ),
      ),
      throwsA(
        isA<NotebookError>().having(
          (error) => error.message,
          'message',
          'A notebook cell has too many outputs to preview.',
        ),
      ),
    );
  });

  test('outputs are read in T3\'s order of preference, with streams merged '
      'and terminal codes resolved', () {
    final cells = readNotebook(
      jsonEncode({
        'nbformat': 4,
        'metadata': {
          'kernelspec': {'language': 'python3'},
        },
        'cells': [
          {
            'cell_type': 'code',
            'source': '',
            'outputs': [
              {'output_type': 'stream', 'name': 'stdout', 'text': 'a'},
              {'output_type': 'stream', 'name': 'stdout', 'text': 'b\n'},
              {
                'output_type': 'stream',
                'name': 'stderr',
                'text': 'abc\rX\u001b]0;title\u0007\n',
              },
              {'output_type': 'error', 'ename': 'KeyError', 'evalue': 'k'},
              {
                'output_type': 'display_data',
                'data': {'text/markdown': '**m**'},
              },
              {
                'output_type': 'display_data',
                'data': {
                  'image/png': base64Encode([1, 2, 3]),
                  'text/html':
                      '<img src="data:image/png;base64,${base64Encode([1, 2])}">',
                  'text/plain': 'plain',
                },
              },
              {
                'output_type': 'display_data',
                'data': {'text/plain': ''},
              },
            ],
          },
        ],
      }),
    );
    expect(cells.language, 'python');
    final outputs = cells.cells.single.outputs;
    expect(outputs.map((output) => output.text), [
      'ab\n',
      'Xbc\n',
      'KeyError: k',
      '**m**',
      'plain',
    ]);
  });

  test('a cell too large to show says so', () {
    expect(
      () => readNotebook(
        notebookJson(
          cells: [
            {'cell_type': 'code', 'source': 'x' * 256001, 'outputs': []},
          ],
        ),
      ),
      throwsA(
        isA<NotebookError>().having(
          (error) => error.message,
          'message',
          'A notebook cell is too large to preview.',
        ),
      ),
    );
  });

  test('HTML outputs keep only T3\'s allowed tags and attributes', () {
    expect(
      sanitizeNotebookHtml(
        '<table onclick="x()"><tr><th colspan="2" style="c">A &amp; B</th>'
        '</tr></table><script>alert(1)</script><a href="https://e">link</a>'
        '<img src="https://e/x.png"><img src="data:image/png;base64,'
        '${base64Encode(png)}" alt="p"><p>1 < 2<!-- hidden --></p>'
        '<style>p{}</style><b>open',
      ),
      '<table><tr><th colspan="2">A &amp; B</th></tr></table>link'
      '<img src="data:image/png;base64,${base64Encode(png)}" alt="p">'
      '<p>1 &lt; 2</p><b>open</b>',
    );
  });

  testWidgets('an HTML output shows its cleaned page without scripts, and a '
      'notebook over 8 MB is not read', (tester) async {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    final shown = <String, String>{};
    NotebookPreview.htmlView = (document, label) {
      shown[label] = document;
      return const SizedBox(height: 10);
    };
    addTearDown(() => NotebookPreview.htmlView = (_, _) => const SizedBox());
    Future<void> show(String text, int size) => tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: NotebookPreview(key: ValueKey(size), text: text, size: size),
        ),
      ),
    );
    await show(notebookJson(), 100);
    final document = shown['Cell 2 HTML output']!;
    expect(document, contains('<body><b>x</b></body>'));
    expect(document, contains("default-src 'none'"));

    await show(notebookJson(), maxNotebookBytes + 1);
    expect(
      find.text('Notebook preview limited to files under 8 MB.'),
      findsOneWidget,
    );
  });

  testWidgets('Show more cells shows the rest of a long notebook', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(800, 4000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final cells = List.filled(21, {'cell_type': 'raw', 'source': 'raw'});
    await pumpApp(
      tester,
      Scaffold(
        body: NotebookPreview(text: notebookJson(cells: cells), size: 1),
      ),
    );
    await tap(tester, find.text('Show more cells (1 remaining)'));
    expectNone(find.textContaining('Show more cells'));
  });
}
