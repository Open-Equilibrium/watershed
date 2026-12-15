import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../format.dart';
import '../highlight.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'html_render.dart';
import 'notebook_html.dart';
import 'notebook_html_webkit.dart';

const _maxCells = 500;
const _maxOutputs = 100;
const _maxText = 256000;
const _maxImage = 4 * 1024 * 1024;
const maxNotebookBytes = 8 * 1024 * 1024;
const _page = 20;
const _images = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
final _ansi = RegExp(r'\x1B\[[0-?]*[ -/]*[@-~]');
final _osc = RegExp(r'\x1B\][^\x07\x1B]*(?:\x07|\x1B\\)?');
const _tooLarge = NotebookError('A notebook cell is too large to preview.');

class NotebookError implements Exception {
  const NotebookError(this.message);

  final String message;

  @override
  String toString() => message;
}

typedef NotebookOutput = ({String? text, Uint8List? image, String? html});
typedef NotebookCell = ({
  String kind,
  String source,
  List<NotebookOutput> outputs,
});
typedef Notebook = ({String language, List<NotebookCell> cells});

String _joined(Object? value) {
  final text = switch (value) {
    final String text => text,
    final List<Object?> parts => parts.whereType<String>().join(),
    _ => '',
  };
  if (text.length > _maxText) throw _tooLarge;
  return text;
}

String _terminal(String text) => [
  for (final line
      in text.replaceAll(_osc, '').replaceAll(_ansi, '').split('\n'))
    line
        .split('\r')
        .fold<String>(
          '',
          (shown, part) => part.length >= shown.length
              ? part
              : part + shown.substring(part.length),
        ),
].join('\n');

NotebookOutput _text(String text) => (text: text, image: null, html: null);

NotebookOutput? _output(Map<Object?, Object?> output) {
  switch (output['output_type']) {
    case 'stream':
      final text = _terminal(_joined(output['text']));
      return text.isEmpty ? null : _text(text);
    case 'error':
      final traceback = output['traceback'];
      final text = _terminal(
        _joined(
          traceback is List ? traceback.whereType<String>().join('\n') : '',
        ),
      );
      if (text.isNotEmpty) return _text(text);
      final name = output['ename'], value = output['evalue'];
      return name is String && name.isNotEmpty
          ? _text(value is String && value.isNotEmpty ? '$name: $value' : name)
          : null;
    case 'execute_result' || 'display_data':
      final data = output['data'];
      if (data is! Map) return null;
      for (final mime in _images) {
        final encoded = switch (data[mime]) {
          final String text => text,
          final List<Object?> parts => parts.whereType<String>().join(),
          _ => '',
        };
        if (encoded.isEmpty || encoded.length > _maxImage) continue;
        if (imageOf(encoded) case final bytes?) {
          return (text: null, image: bytes, html: null);
        }
      }
      final html = _joined(data['text/html']);
      if (html.trim().isNotEmpty && htmlImagesValid(html)) {
        return (text: null, image: null, html: html);
      }
      for (final mime in ['text/plain', 'text/markdown']) {
        final text = _terminal(_joined(data[mime]));
        if (text.isNotEmpty) return _text(text);
      }
  }
  return null;
}

List<NotebookOutput> _outputs(Object? outputs) {
  if (outputs is! List) return const [];
  final merged = <Map<Object?, Object?>>[];
  var length = 0;
  for (final output in outputs.whereType<Map<Object?, Object?>>()) {
    final last = merged.lastOrNull;
    if (output['output_type'] != 'stream') {
      merged.add(output);
      continue;
    }
    final part = _joined(output['text']);
    if (last?['output_type'] == 'stream' && last?['name'] == output['name']) {
      length += part.length;
      if (length > _maxText) throw _tooLarge;
      (last!['text']! as List<Object?>).add(part);
    } else {
      length = part.length;
      merged.add({
        ...output,
        'text': <Object?>[part],
      });
    }
  }
  if (merged.length > _maxOutputs) {
    throw const NotebookError(
      'A notebook cell has too many outputs to preview.',
    );
  }
  return [for (final output in merged) ?_output(output)];
}

String _language(Object? metadata) {
  final named = switch (metadata) {
    {'language_info': {'name': final String name}} when name.isNotEmpty => name,
    {'kernelspec': {'language': final String name}} => name,
    _ => '',
  }.toLowerCase();
  final language = named == 'python3'
      ? 'python'
      : named.startsWith('julia-')
      ? 'julia'
      : named.replaceAll(RegExp(r'[^a-z0-9_+#.-]'), '');
  if (language.isEmpty) return 'text';
  return language.length > 40 ? language.substring(0, 40) : language;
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
  return (
    language: _language(decoded['metadata']),
    cells: [
      for (final cell in cells.whereType<Map<Object?, Object?>>())
        (
          kind: switch (cell['cell_type']) {
            'markdown' => 'markdown',
            'raw' => 'raw',
            _ => 'code',
          },
          source: _joined(cell['source']),
          outputs: _outputs(cell['outputs']),
        ),
    ],
  );
}

class NotebookPreview extends StatefulWidget {
  const NotebookPreview({super.key, required this.text, required this.size});

  final String text;
  final int size;

  static Widget Function(String document, String label) htmlView =
      webKitNotebookHtmlView;

  @override
  State<NotebookPreview> createState() => _NotebookPreviewState();
}

class _NotebookPreviewState extends State<NotebookPreview> {
  late final Object _read = () {
    if (widget.size > maxNotebookBytes) {
      return const NotebookError(
        'Notebook preview limited to files under 8 MB.',
      );
    }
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
                (html: final String html, text: _, image: _) =>
                  NotebookPreview.htmlView(
                    notebookHtmlDocument(
                      sanitizeNotebookHtml(html),
                      dark: Theme.of(context).brightness == Brightness.dark,
                      background: cssHex(context.ws.canvas),
                    ),
                    'Cell $number HTML output',
                  ),
                (image: final Uint8List bytes, text: _, html: _) =>
                  Image.memory(
                    bytes,
                    fit: BoxFit.contain,
                    alignment: Alignment.centerLeft,
                    errorBuilder: (context, error, stack) =>
                        const SizedBox.shrink(),
                  ),
                (text: final String text, image: _, html: _) => SelectableText(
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
