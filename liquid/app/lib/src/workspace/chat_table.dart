import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../copied.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'chat_code.dart' show ChatCodeScope;
import 'paste.dart' show writeClipboard, writeRichClipboard;

enum TableCopy {
  markdown('Copy as Markdown'),
  csv('Copy as CSV'),
  html('Copy as HTML'),
  chat('Copy for chat apps'),
  png('Copy as PNG');

  const TableCopy(this.label);

  final String label;
}

String tableAsMarkdown(List<List<String>> rows) {
  String line(Iterable<String> cells) => '| ${cells.join(' | ')} |';
  return [
    for (final (index, row) in _even(rows).indexed) ...[
      line(row.map((cell) => cell.replaceAll('|', r'\|'))),
      if (index == 0) line(row.map((_) => '---')),
    ],
  ].join('\n');
}

final _calculated = RegExp(
  r'^\s*[=+\-@＝＋－＠].*[\p{L}\p{N}]',
  unicode: true,
  dotAll: true,
);
final _number = RegExp(r'^[+-](?:\d[\d.,]*|\.\d+)(?:[eE][+-]?\d+)?\s*%?$');

String _asText(String cell) =>
    _calculated.hasMatch(cell) && !_number.hasMatch(cell.trim())
    ? "'$cell"
    : cell;

String tableAsCsv(List<List<String>> rows) {
  final quoted = RegExp('[",\n\u2028\u2029]');
  return [
    for (final row in rows)
      row
          .map(_asText)
          .map(
            (cell) => quoted.hasMatch(cell) || cell != cell.trim()
                ? '"${cell.replaceAll('"', '""')}"'
                : cell,
          )
          .join(','),
  ].join('\n');
}

String tableAsHtml(List<List<String>> rows) {
  const cell = 'border:1px solid #d0d7de;padding:6px 12px;vertical-align:top';
  const header =
      '$cell;background-color:#f6f8fa;color:#1f2328;font-weight:600;text-align:left';
  String row(List<String> cells, String tag, String style) =>
      '    <tr>${[for (final text in cells) '<$tag style="$style">${_escaped(_asText(text))}</$tag>'].join()}</tr>';
  return [
    '<table dir="ltr" style="border-collapse:collapse">',
    for (final (index, cells) in rows.indexed)
      if (index == 0) ...[
        '  <thead>',
        row(cells, 'th', header),
        '  </thead>',
        if (rows.length > 1) '  <tbody>',
      ] else
        row(cells, 'td', cell),
    if (rows.length > 1) '  </tbody>',
    '</table>',
  ].join('\n');
}

({String text, String html}) tableForChat(List<List<String>> rows) {
  final even = _even(rows);
  final widths = [
    for (var column = 0; column < even.first.length; column++)
      even.map((row) => _width(row[column])).fold(1, math.max),
  ];
  String line(List<String> cells) => [
    for (final (column, cell) in cells.indexed)
      cell + ' ' * (widths[column] - _width(cell)),
  ].join('  ').trimRight();
  final aligned = [
    line(even.first),
    widths.map((width) => '-' * width).join('  '),
    for (final row in even.skip(1)) line(row),
  ].join('\n');
  var fence = '```';
  while (aligned.contains(fence)) {
    fence += '`';
  }
  return (
    text: '$fence\n$aligned\n$fence',
    html: '$_charset<pre>${_escaped(aligned)}</pre>',
  );
}

const _charset = '<meta charset="utf-8">';

const _shownAsEmoji = r'\p{Emoji_Presentation}|\ufe0f|\u20e3';
final _emoji = RegExp(_shownAsEmoji, unicode: true);
const _wide = [
  (0x1100, 0x115f),
  (0x2e80, 0x3029),
  (0x302e, 0x3098),
  (0x309b, 0xa4cf),
  (0xac00, 0xd7a3),
  (0xf900, 0xfaff),
  (0xfe30, 0xfe4f),
  (0xff00, 0xff60),
  (0xffe0, 0xffe6),
  (0x1f1e6, 0x1f1ff),
  (0x20000, 0x3fffd),
];

bool _isWide(String character) =>
    _emoji.hasMatch(character) ||
    character.runes.any(
      (rune) => _wide.any((range) => rune >= range.$1 && rune <= range.$2),
    );

int _width(String text) => text.characters.fold(
  0,
  (width, character) => width + (_isWide(character) ? 2 : 1),
);

List<List<String>> _even(List<List<String>> rows) {
  final columns = rows.map((row) => row.length).fold(0, math.max);
  return [
    for (final row in rows)
      [...row, for (var at = row.length; at < columns; at++) ''],
  ];
}

String _escaped(String text) =>
    const HtmlEscape(HtmlEscapeMode.attribute).convert(text);

class ChatTable extends StatefulWidget {
  const ChatTable({super.key, required this.rows, required this.table});

  final List<List<String>> rows;
  final Widget table;

  @override
  State<ChatTable> createState() => _ChatTableState();
}

class _ChatTableState extends State<ChatTable> with Copied {
  final _drawn = GlobalKey();

  Future<void> _copy(TableCopy format) {
    final rows = widget.rows;
    switch (format) {
      case TableCopy.markdown:
        return writeClipboard(tableAsMarkdown(rows));
      case TableCopy.csv:
        return writeClipboard(tableAsCsv(rows));
      case TableCopy.html:
        final html = tableAsHtml(rows);
        return writeRichClipboard(text: html, html: '$_charset$html');
      case TableCopy.chat:
        final (:text, :html) = tableForChat(rows);
        return writeRichClipboard(text: text, html: html);
      case TableCopy.png:
        return _copyPicture();
    }
  }

  Future<void> _copyPicture() async {
    final drawn =
        _drawn.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final paper = context.ws.card;
    final table = await drawn.toImage(
      pixelRatio: math.max(2, View.of(context).devicePixelRatio),
    );
    final recorder = ui.PictureRecorder();
    Canvas(recorder)
      ..drawColor(paper, BlendMode.src)
      ..drawImage(table, Offset.zero, Paint());
    final picture = recorder.endRecording();
    final image = await picture.toImage(table.width, table.height);
    picture.dispose();
    table.dispose();
    final png = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    await writeRichClipboard(image: png!.buffer.asUint8List());
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: RepaintBoundary(key: _drawn, child: widget.table),
      ),
      Align(
        alignment: Alignment.centerRight,
        child: MenuButton<TableCopy>(
          icon: copied ? LucideIcons.check : LucideIcons.copy,
          tooltip: copied ? 'Copied' : 'Copy table',
          end: true,
          onSelected: (format) => unawaited(
            copying(_copy(format), onError: ChatCodeScope.of(context)?.onError),
          ),
          entries: (choose) => [
            for (final format in TableCopy.values)
              MenuRow(label: format.label, onTap: () => choose(format)),
          ],
        ),
      ),
    ],
  );
}
