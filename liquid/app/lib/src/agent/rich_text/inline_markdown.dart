import '../../editing/lines.dart';

enum InlineMark { bold, italic, strike, code }

typedef InlinePiece = ({int start, int end, Set<InlineMark> marks});

const inlineDelimiters = {
  InlineMark.bold: '**',
  InlineMark.italic: '*',
  InlineMark.strike: '~~',
  InlineMark.code: '`',
};

final _punctuation = RegExp(r'^(?!\uFFFC)[\p{P}\p{S}]', unicode: true);
final _cjk = RegExp(
  r'^[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}\p{sc=Bopomofo}\u3000-\u303F\uFF00-\uFFEF]',
  unicode: true,
);
final _blank = RegExp(r'\s');
final _openTag = RegExp(
  r'''<[A-Za-z][A-Za-z0-9-]*(?:\s+[A-Za-z_:][\w.:-]*(?:\s*=\s*(?:[^\s"'=<>`]+|'[^']*'|"[^"]*"))?)*\s*/?>''',
);
final _delimiters = RegExp(r'[*~`\\]');

class _Frame {
  _Frame(this.delimiter, this.mark, this.start);

  final String delimiter;
  final InlineMark mark;
  final int start;
  final pieces = <InlinePiece>[];
}

List<InlinePiece> inlineMarkdown(
  String text, [
  Iterable<({int start, int end})> whole = const [],
]) {
  for (final (:start, :end) in whole) {
    text = text.replaceRange(start, end, '\uFFFC' * (end - start));
  }
  text = Lines.drawn(text);
  final root = <InlinePiece>[];
  if (text.isEmpty) return root;
  if (!text.contains(_delimiters)) {
    return [(start: 0, end: text.length, marks: const {})];
  }
  final stack = <_Frame>[];
  void push(int start, int end, [Set<InlineMark> marks = const {}]) {
    if (end <= start) return;
    final pieces = stack.isEmpty ? root : stack.last.pieces;
    final last = pieces.lastOrNull;
    if (last != null && last.end == start && _same(last.marks, marks)) {
      pieces.last = (start: last.start, end: end, marks: marks);
    } else {
      pieces.add((start: start, end: end, marks: marks));
    }
  }

  void literal(_Frame frame) {
    push(frame.start, frame.start + frame.delimiter.length);
    for (final piece in frame.pieces) {
      push(piece.start, piece.end, piece.marks);
    }
  }

  int run(int at) {
    var end = at;
    while (end < text.length && text[end] == text[at]) {
      end++;
    }
    return end;
  }

  var index = 0;
  while (index < text.length) {
    final char = text[index];
    if (char == r'\') {
      final end = index + 2 < text.length ? index + 2 : text.length;
      push(index, end);
      index = end;
      continue;
    }
    if (char == '<') {
      final tag = _openTag.matchAsPrefix(text, index)?[0];
      if (tag != null && tag.contains('`')) {
        push(index, index + tag.length);
        index += tag.length;
        continue;
      }
    }
    if (char == '`') {
      final open = run(index);
      final length = open - index;
      var close = -1;
      for (var at = open; at < text.length && text[at] != '\n';) {
        if (text[at] != '`') {
          at++;
          continue;
        }
        final end = run(at);
        if (end - at == length) {
          close = at;
          break;
        }
        at = end;
      }
      if (close < 0) {
        push(index, open);
        index = open;
      } else if (length == 1) {
        push(open, close, const {InlineMark.code});
        index = close + 1;
      } else {
        push(index, close + length);
        index = close + length;
      }
      continue;
    }
    if (char != '*' && char != '~') {
      var end = text.indexOf(_plainEnd, index + 1);
      if (end < 0) end = text.length;
      push(index, end);
      index = end;
      continue;
    }
    final end = run(index);
    if (char == '~' && end - index != 2) {
      push(index, end);
      index = end;
      continue;
    }
    final before = _before(text, index);
    final after = _after(text, end);
    bool punctuation(String c) => _punctuation.hasMatch(c) && !_cjk.hasMatch(c);
    bool flanks(String c) =>
        c.isEmpty ||
        _blank.hasMatch(c) ||
        _punctuation.hasMatch(c) ||
        _cjk.hasMatch(c);
    final canClose =
        before.isNotEmpty &&
        !_blank.hasMatch(before) &&
        (!punctuation(before) || flanks(after));
    final canOpen =
        after.isNotEmpty &&
        !_blank.hasMatch(after) &&
        (!punctuation(after) || flanks(before));
    final runStart = index;
    while (index < end) {
      final top = stack.lastOrNull;
      final below = stack.length > 1 ? stack[stack.length - 2] : null;
      if (canClose &&
          end - index == 2 &&
          top?.mark == InlineMark.italic &&
          top!.delimiter == char &&
          below?.mark == InlineMark.bold &&
          text.startsWith(below!.delimiter, index) &&
          below.start + 2 == top.start) {
        stack
          ..length -= 2
          ..add(_Frame(char, InlineMark.italic, below.start));
        for (final piece in top.pieces) {
          push(piece.start, piece.end, {InlineMark.bold, ...piece.marks});
        }
        index += 2;
        continue;
      }
      final opensNestedBold =
          top?.mark == InlineMark.italic &&
          end - index == 2 &&
          canOpen &&
          char == '*' &&
          !stack.any((frame) => frame.mark == InlineMark.bold);
      if (!opensNestedBold &&
          canClose &&
          top != null &&
          top.start < runStart &&
          text.startsWith(top.delimiter, index) &&
          index + top.delimiter.length <= end) {
        stack.removeLast();
        for (final piece in top.pieces) {
          push(piece.start, piece.end, {top.mark, ...piece.marks});
        }
        index += top.delimiter.length;
      } else if (canOpen) {
        final length = end - index >= 2 ? 2 : 1;
        final mark = char == '~'
            ? InlineMark.strike
            : length == 2
            ? InlineMark.bold
            : InlineMark.italic;
        if (top != null &&
            top.mark == mark &&
            top.delimiter[0] == char &&
            top.start < runStart) {
          stack.removeLast();
          literal(top);
        } else if (stack.any((frame) => frame.mark == mark)) {
          push(index, end);
          index = end;
          continue;
        }
        stack.add(_Frame(char * length, mark, index));
        index += length;
      } else {
        push(index, end);
        index = end;
      }
    }
  }
  while (stack.isNotEmpty) {
    literal(stack.removeLast());
  }
  return root;
}

final _plainEnd = RegExp(r'[*~`\\<]');

String _before(String text, int at) {
  if (at == 0) return '';
  final unit = text.codeUnitAt(at - 1);
  final paired = at > 1 && unit >= 0xDC00 && unit <= 0xDFFF;
  return text.substring(at - (paired ? 2 : 1), at);
}

String _after(String text, int at) {
  if (at >= text.length) return '';
  final unit = text.codeUnitAt(at);
  final paired = at + 1 < text.length && unit >= 0xD800 && unit <= 0xDBFF;
  return text.substring(at, at + (paired ? 2 : 1));
}

bool _same(Set<InlineMark> a, Set<InlineMark> b) =>
    a.length == b.length && a.containsAll(b);
