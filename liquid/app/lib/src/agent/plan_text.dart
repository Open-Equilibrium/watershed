import 'dart:convert';

import '../workspace/markdown_view.dart' show chatMarkdownPlainText;

final _heading = RegExp(r'^ {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$');
final _fence = RegExp(r'^[ \t>]*(`{3,}|~{3,})(.*)$');

class PlanText {
  factory PlanText(String markdown) {
    final lines = const LineSplitter().convert(
      markdown.replaceFirst('\ufeff', '').trimRight(),
    );
    String? fence;
    var title = -1;
    for (final (index, line) in lines.indexed) {
      fence = _after(line, fence);
      if (fence == null && (_heading.firstMatch(line)?[1] ?? '').isNotEmpty) {
        title = index;
        break;
      }
    }
    final body = title < 0 ? lines : lines.sublist(title + 1);
    final first = body.indexWhere((line) => line.trim().isNotEmpty);
    final summary =
        title >= 0 &&
        first >= 0 &&
        _heading.firstMatch(body[first])?[1]?.toLowerCase() == 'summary';
    final before = title <= 0 ? '' : lines.sublist(0, title).join('\n').trim();
    final after = first < 0
        ? ''
        : body.sublist(summary ? first + 1 : first).join('\n').trim();
    final source = title < 0 ? null : _heading.firstMatch(lines[title])![1]!;
    return PlanText._(
      markdown,
      source == null ? null : chatMarkdownPlainText(source).trim(),
      [before, after].where((part) => part.isNotEmpty).join('\n\n'),
    );
  }

  const PlanText._(this._markdown, this._title, this.body);

  static const _previewLines = 10;

  final String _markdown;
  final String? _title;
  final String body;

  String get title => _title ?? 'Proposed plan';

  String get exported => '${_markdown.trimRight()}\n';

  bool get folds =>
      _markdown.length > 900 ||
      const LineSplitter().convert(_markdown).length > 20;

  String get preview {
    final shown = <String>[];
    String? fence;
    var visible = 0;
    for (final line in const LineSplitter().convert(body)) {
      if (line.trim().isNotEmpty && visible++ == _previewLines) {
        return [...shown, ?fence, '', '...'].join('\n');
      }
      fence = _after(line, fence);
      shown.add(line);
    }
    return body;
  }

  String get fileName {
    var slug = title
        .toLowerCase()
        .replaceAll(RegExp(r'''[`'".,!?()[\]{}]+'''), '')
        .replaceAll(RegExp(r'[^\p{L}\p{M}\p{N}]+', unicode: true), '-')
        .replaceFirst(RegExp('^-+'), '');
    while (utf8.encode(slug).length > 240) {
      slug = String.fromCharCodes(slug.runes.take(slug.runes.length - 1));
    }
    slug = slug.replaceFirst(RegExp(r'-+$'), '');
    if (_title == null || slug.isEmpty) return 'plan.md';
    return RegExp(r'^(?:con|prn|aux|nul|(?:com|lpt)[1-9])$').hasMatch(slug)
        ? '$slug-plan.md'
        : '$slug.md';
  }

  static String? _after(String line, String? open) {
    final match = _fence.firstMatch(line);
    if (match == null) return open;
    final marks = match[1]!;
    if (open == null) return marks;
    final closes =
        marks[0] == open[0] &&
        marks.length >= open.length &&
        match[2]!.trim().isEmpty;
    return closes ? null : open;
  }
}
