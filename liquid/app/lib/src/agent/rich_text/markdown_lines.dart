import '../../editing/lines.dart';

enum LineKind {
  prose,
  heading,
  quote,
  bullet,
  ordered,
  task,
  rule,
  opening,
  code,
  closing,
}

class MarkdownLine {
  const MarkdownLine(
    this.kind, {
    this.marker = '',
    this.lead = 0,
    this.level = 0,
    this.checked = false,
    this.fence,
    this.start = 0,
  });

  static const prose = MarkdownLine(LineKind.prose);

  final LineKind kind;
  final String marker;
  final int lead;
  final int level;
  final bool checked;
  final String? fence;
  final int start;

  bool get list =>
      kind == LineKind.bullet ||
      kind == LineKind.ordered ||
      kind == LineKind.task;

  bool get startsAtOne =>
      int.parse(marker.substring(0, marker.length - 1)) == 1;

  bool get inCode =>
      kind == LineKind.opening ||
      kind == LineKind.code ||
      kind == LineKind.closing;

  static final _task = RegExp(r'^([ \t]*)-[ \t]+\[([ xX])\]([ \t]*)');
  static final _ordered = RegExp(r'^([ \t]*)(\d{1,9}[.)])((?:[ \t]+)|$)');
  static final _bullet = RegExp(r'^([ \t]*)([-*+])((?:[ \t]+)|$)');
  static final _heading = RegExp(r'^(#{1,6})([ \t]+)');
  static final _quote = RegExp(r'^>[ \t]*');
  static final _rule = RegExp(r'^([-*_])(?:[ \t]*\1){2,}[ \t]*$');
  static final _fence = RegExp(r'^(`{3,}|~{3,})(.*)$');
  static const _starts = ' \t-*+_#>`~0123456789';

  static ({String fence, String info})? opening(String line) {
    final match = _fence.firstMatch(line);
    if (match == null) return null;
    final (fence, info) = (match[1]!, match[2]!);
    return fence[0] == '`' && info.contains('`')
        ? null
        : (fence: fence, info: info);
  }

  static bool closes(String line, String fence) {
    final match = _fence.firstMatch(line);
    return match != null &&
        match[2]!.trim().isEmpty &&
        match[1]![0] == fence[0] &&
        match[1]!.length >= fence.length;
  }

  static MarkdownLine of(String line) {
    if (line.isEmpty || !_starts.contains(line[0])) return prose;
    if (opening(line) case (:final fence, info: _)) {
      return MarkdownLine(LineKind.opening, fence: fence);
    }
    if (_rule.hasMatch(line)) return const MarkdownLine(LineKind.rule);
    if (_heading.firstMatch(line) case final match?) {
      return MarkdownLine(
        LineKind.heading,
        lead: match.end,
        level: match[1]!.length,
      );
    }
    if (_quote.firstMatch(line) case final match?) {
      return MarkdownLine(LineKind.quote, marker: match[0]!, lead: match.end);
    }
    final task = _task.firstMatch(line);
    if (task != null && (task.end == line.length || task[3]!.isNotEmpty)) {
      return MarkdownLine(
        LineKind.task,
        marker: '-',
        lead: task.end,
        checked: task[2] != ' ',
        start: task[1]!.length,
      );
    }
    for (final (kind, form) in [
      (LineKind.ordered, _ordered),
      (LineKind.bullet, _bullet),
    ]) {
      if (form.firstMatch(line) case final match?) {
        return MarkdownLine(
          kind,
          marker: match[2]!,
          lead: match.end,
          start: match[1]!.length,
        );
      }
    }
    return prose;
  }
}

enum LineHold { waiting, kept }

class MarkdownLines {
  var _lines = <MarkdownLine>[];
  var _holds = <int, LineHold>{};
  ({int line, String wide, String fence})? widened;

  int get count => _lines.length;

  MarkdownLine operator [](int line) => _lines[line];

  LineHold? holdOf(int line) => _holds[line];

  Iterable<int> get waiting => [
    for (final MapEntry(key: line, value: hold) in _holds.entries)
      if (hold == LineHold.waiting) line,
  ];

  void hold(int line, LineHold? hold, Lines lines) {
    if (_holds[line] == hold) return;
    hold == null ? _holds.remove(line) : _holds[line] = hold;
    follow(lines, (line: line, removed: 0, added: 0));
  }

  MarkdownLine _after(int line, String text) {
    final above = line == 0 ? null : _lines[line - 1];
    final fence = above == null || above.kind == LineKind.closing
        ? null
        : above.fence;
    if (fence == null) {
      if (!_holds.containsKey(line)) return MarkdownLine.of(text);
      if (MarkdownLine.of(text).kind == LineKind.prose) _holds.remove(line);
      return MarkdownLine.prose;
    }
    return MarkdownLine.closes(text, fence)
        ? MarkdownLine(LineKind.closing, fence: fence)
        : MarkdownLine(LineKind.code, fence: fence);
  }

  void follow(Lines lines, LineSplice? splice) {
    var line = 0;
    var last = lines.count - 1;
    if (splice == null) {
      _lines = List.filled(lines.count, MarkdownLine.prose, growable: true);
      _holds = {};
    } else {
      line = splice.line;
      last = line + splice.added;
      if (_holds.isNotEmpty && splice.removed + splice.added > 0) {
        final moved = splice.added - splice.removed;
        _holds = {
          for (final MapEntry(key: at, value: hold) in _holds.entries)
            if (at <= line)
              at: hold
            else if (at > line + splice.removed)
              at + moved: hold,
        };
      }
      _lines.replaceRange(
        line + 1,
        line + 1 + splice.removed,
        List.filled(splice.added, MarkdownLine.prose),
      );
    }
    for (; line < lines.count; line++) {
      final before = _lines[line];
      final now = _after(line, lines.shown(line));
      _lines[line] = now;
      if (line >= last &&
          now.fence == before.fence &&
          (now.kind == LineKind.closing) == (before.kind == LineKind.closing)) {
        break;
      }
    }
  }

  ({int first, int last})? codeAt(int line) {
    if (!_lines[line].inCode) return null;
    var first = line;
    while (_lines[first].kind != LineKind.opening) {
      first--;
    }
    var last = line;
    while (_lines[last].kind != LineKind.closing &&
        last + 1 < count &&
        _lines[last + 1].inCode &&
        _lines[last + 1].kind != LineKind.opening) {
      last++;
    }
    return (first: first, last: last);
  }

  bool separates(int line, Lines lines) {
    if (_lines[line].kind != LineKind.prose ||
        lines.shown(line).isNotEmpty ||
        line == 0 ||
        line + 1 >= count) {
      return false;
    }
    bool blank(int at) =>
        _lines[at].kind == LineKind.prose && lines.shown(at).isEmpty;
    final above = _lines[line - 1];
    var next = line + 1;
    if (above.kind == LineKind.quote) {
      return _lines[next].kind == LineKind.prose && !blank(next);
    }
    while (next < count && blank(next)) {
      next++;
    }
    if (next == count) return false;
    final below = _lines[next];
    if (above.list) return below.kind == LineKind.prose;
    if (above.kind != LineKind.prose || blank(line - 1)) return false;
    return below.kind == LineKind.ordered && !below.startsAtOne;
  }
}
