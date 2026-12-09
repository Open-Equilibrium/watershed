import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../format.dart';
import '../highlight.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';

const _maxCells = 500;
const _maxOutputs = 100;
const _maxText = 256 * 1024;
const _maxImage = 4 * 1024 * 1024;
const _page = 20;
const _images = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
final _ansi = RegExp(r'\x1B\[[0-?]*[ -/]*[@-~]');

class NotebookError implements Exception {
  const NotebookError(this.message);

  final String message;

  @override
  String toString() => message;
}

typedef NotebookOutput = ({String? text, Uint8List? image});
typedef NotebookCell = ({
  String kind,
  String source,
  List<NotebookOutput> outputs,
});
typedef Notebook = ({String language, List<NotebookCell> cells});

String _joined(Object? value, int limit) {
  final text = switch (value) {
    final String text => text,
    final List<Object?> parts => parts.whereType<String>().join(),
    _ => '',
  };
  return text.length > limit ? text.substring(0, limit) : text;
}

NotebookOutput? _output(Map<Object?, Object?> output) {
  switch (output['output_type']) {
    case 'stream':
      return (text: _joined(output['text'], _maxText), image: null);
    case 'error':
      final traceback = output['traceback'];
      final lines = traceback is List
          ? traceback.whereType<String>().join('\n')
          : '';
      return (
        text: _joined(lines, _maxText).replaceAll(_ansi, ''),
        image: null,
      );
    case 'execute_result' || 'display_data':
      final data = output['data'];
      if (data is! Map) return null;
      for (final mime in _images) {
        final encoded = _joined(
          data[mime],
          _maxImage,
        ).replaceAll(RegExp(r'\s'), '');
        if (encoded.isEmpty) continue;
        try {
          return (text: null, image: base64Decode(encoded));
        } on FormatException {
          continue;
        }
      }
      final plain = _joined(data['text/plain'], _maxText);
      return plain.isEmpty
          ? null
          : (text: plain.replaceAll(_ansi, ''), image: null);
  }
  return null;
}

Notebook readNotebook(String text) {
  final Object? decoded;
  try {
    decoded = jsonDecode(text);
  } on FormatException {
    throw const NotebookError('This notebook is not valid JSON.');
  }
  const unsupported = NotebookError(
    'Preview supports version 4 notebooks with up to 500 cells.',
  );
  if (decoded is! Map || decoded['nbformat'] != 4) throw unsupported;
  final cells = decoded['cells'];
  if (cells is! List || cells.length > _maxCells) throw unsupported;
  final metadata = decoded['metadata'];
  final language = switch (metadata) {
    {'language_info': {'name': final String name}} => name,
    {'kernelspec': {'language': final String name}} => name,
    _ => 'code',
  };
  return (
    language: language,
    cells: [
      for (final cell in cells.whereType<Map<Object?, Object?>>())
        (
          kind: switch (cell['cell_type']) {
            'markdown' => 'markdown',
            'raw' => 'raw',
            _ => 'code',
          },
          source: _joined(cell['source'], _maxText),
          outputs: switch (cell['outputs']) {
            final List<Object?> outputs when outputs.length > _maxOutputs =>
              throw const NotebookError(
                'A notebook cell has too many outputs to preview.',
              ),
            final List<Object?> outputs => [
              for (final output in outputs.whereType<Map<Object?, Object?>>())
                ?_output(output),
            ],
            _ => const [],
          },
        ),
    ],
  );
}

class NotebookPreview extends StatefulWidget {
  const NotebookPreview({super.key, required this.text, required this.size});

  final String text;
  final int size;

  @override
  State<NotebookPreview> createState() => _NotebookPreviewState();
}

class _NotebookPreviewState extends State<NotebookPreview> {
  late final Object _read = () {
    try {
      return readNotebook(widget.text);
    } on NotebookError catch (error) {
      return error;
    }
  }();
  int _visible = _page;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final read = _read;
    if (read is NotebookError) {
      return Center(child: Text(read.message, style: muted));
    }
    final notebook = read as Notebook;
    final cells = notebook.cells;
    final shown = cells.take(_visible).toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: ws.border)),
          ),
          child: Text(
            '${plural(cells.length, 'cell')} · ${notebook.language} · '
            '${widget.size == 0 ? '0 bytes' : formatBytes(widget.size)}',
            style: muted,
          ),
        ),
        Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          color: ws.subtle,
          child: Text(
            'Saved outputs only. Code is never executed.',
            style: muted,
          ),
        ),
        Expanded(
          child: cells.isEmpty
              ? Center(child: Text('This notebook is empty.', style: muted))
              : ListView(
                  key: const Key('notebook cells'),
                  padding: const EdgeInsets.all(WsMetrics.space4),
                  children: [
                    for (final (index, cell) in shown.indexed)
                      _Cell(
                        cell: cell,
                        number: index + 1,
                        language: notebook.language,
                      ),
                    if (cells.length > shown.length)
                      Center(
                        child: TextButton(
                          onPressed: () => setState(() => _visible += _page),
                          child: Text(
                            'Show more cells (${cells.length - shown.length} remaining)',
                          ),
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

class _Cell extends StatelessWidget {
  const _Cell({
    required this.cell,
    required this.number,
    required this.language,
  });

  final NotebookCell cell;
  final int number;
  final String language;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = monoStyle(context);
    final divider = BorderSide(color: ws.border);
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space5),
      decoration: BoxDecoration(
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space1,
            ),
            color: ws.subtle,
            child: Text(
              '${cell.kind == 'code' ? language : cell.kind} · $number',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          ),
          if (cell.kind == 'markdown')
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: MarkdownView(text: cell.source, chat: true),
            )
          else if (cell.source.trim().isNotEmpty)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 360),
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(WsMetrics.space3),
                child: Text.rich(
                  highlight(
                    context,
                    cell.source,
                    language: cell.kind == 'code' ? language : '',
                  ),
                  style: mono,
                ),
              ),
            ),
          for (final output in cell.outputs)
            Container(
              decoration: BoxDecoration(border: Border(top: divider)),
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: switch (output) {
                (image: final Uint8List bytes, text: _) => Image.memory(
                  bytes,
                  fit: BoxFit.contain,
                  alignment: Alignment.centerLeft,
                  errorBuilder: (context, error, stack) =>
                      const SizedBox.shrink(),
                ),
                (text: final String text, image: _) => SelectableText(
                  text,
                  style: mono,
                ),
                _ => const SizedBox.shrink(),
              },
            ),
        ],
      ),
    );
  }
}
