import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/notebook_preview.dart';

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
                'image/png': base64Encode([1, 2, 3]),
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
    expect(outputs[1].image, [1, 2, 3]);
    expect(outputs[2].text, 'x');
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
                  {'output_type': 'stream', 'text': 'x'},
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
}
