import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

import 'lines.dart';

TextChange changeBetween(String before, String now, [int caret = -1]) {
  final shorter = min(before.length, now.length);
  var start = 0;
  var end = 0;
  void grow(int most) {
    while (end < most &&
        before.codeUnitAt(before.length - 1 - end) ==
            now.codeUnitAt(now.length - 1 - end)) {
      end++;
    }
  }

  bool splits(String text, int at) =>
      at < text.length && (text.codeUnitAt(at) & 0xFC00) == 0xDC00;

  if (caret >= 0) grow(min(shorter, now.length - caret));
  while (start < shorter - end &&
      before.codeUnitAt(start) == now.codeUnitAt(start)) {
    start++;
  }
  grow(shorter - start);
  if (start > 0 && (splits(before, start) || splits(now, start))) start--;
  if (end > 0 && splits(before, before.length - end)) end--;
  return (
    start: start,
    removed: before.substring(start, before.length - end),
    inserted: now.substring(start, now.length - end),
  );
}

TextChange _whole(String from, String to) {
  final (:start, :removed, :inserted) = changeBetween(from, to);
  final left = CharacterRange.at(from, start, start + removed.length);
  final came = CharacterRange.at(to, start, start + inserted.length);
  final before = min(left.stringBeforeLength, came.stringBeforeLength);
  final after = min(left.stringAfterLength, came.stringAfterLength);
  return (
    start: before,
    removed: from.substring(before, from.length - after),
    inserted: to.substring(before, to.length - after),
  );
}

typedef Joined = ({TextEditingValue value, TextChange change});

Joined joined(
  String from,
  TextEditingValue mine,
  String theirs, {
  TextChange? change,
  (List<String>, List<String>)? ids,
}) {
  final (:start, :removed, inserted: insert) =
      change ?? _whole(from, mine.text);
  if (mine.text == theirs && from != theirs) {
    return (value: mine, change: (start: start, removed: '', inserted: ''));
  }
  final moves = TextMoves(from, theirs, ids: ids);
  final end = start + removed.length;
  final at = moves.placed(start);
  final to = max(at, moves.placed(end));
  final kept = [
    for (final range in moves.added)
      if (at <= range.start && range.start < to) range.textInside(theirs),
  ].join();
  final text = theirs.replaceRange(at, to, '$insert$kept');
  final grown = text.length - theirs.length;
  int placed(int offset) => offset < start
      ? moves.placed(offset)
      : offset <= start + insert.length
      ? at + offset - start
      : moves.placed(offset - insert.length + removed.length) + grown;
  int whole(int offset) => offset <= 0
      ? offset
      : text.length - CharacterRange.at(text, offset).stringAfterLength;

  final TextEditingValue(:selection, :composing) = mine;
  var first = placed(composing.start);
  var last = placed(composing.end);
  for (final range in moves.added) {
    if (range.end <= at) {
      if (first <= range.start) first = range.end;
    } else {
      final after = range.start < to ? at + insert.length : range.start + grown;
      if (after < last) last = after;
    }
  }
  return (
    value: TextEditingValue(
      text: text,
      selection: TextSelection(
        baseOffset: whole(placed(selection.baseOffset)),
        extentOffset: whole(placed(selection.extentOffset)),
      ),
      composing: composing.isValid
          ? TextRange(start: whole(first), end: whole(max(first, last)))
          : .empty,
    ),
    change: (
      start: at,
      removed: theirs.substring(at, to),
      inserted: '$insert$kept',
    ),
  );
}

typedef _Line = ({int start, String text});
typedef _Move = ({int from, int to, TextChange change});

class TextMoves(
  final String from,
  final String to, {
  (List<String>, List<String>)? ids,
}) {
  this {
    var line = 0;
    var place = 0;
    if (ids case (final old, final next)?) {
      final known = {...old}..remove('');
      final places = {
        for (final (index, id) in next.indexed)
          if (known.contains(id)) id: index,
      };
      for (var index = 0; index < old.length; index++) {
        final at = places[old[index]];
        if (index < line || at == null || at < place) continue;
        _match(line, index, place, at);
        (line, place) = _follow(
          index,
          at,
          gone: (line) => !places.containsKey(old[line]),
          came: (place) => !known.contains(next[place]),
        );
      }
    }
    _match(line, _old.length, place, _new.length);
    added.sort((a, b) => a.start - b.start);
  }

  static const _mostCells = 250000;
  static const TextChange _still = (start: 0, removed: '', inserted: '');

  late final _old = _linesOf(from);
  late final _new = _linesOf(to);
  final _moves = <_Move>[];
  final added = <TextRange>[];

  static List<_Line> _linesOf(String text) {
    final lines = <_Line>[];
    var start = 0;
    for (final line in text.split('\n')) {
      lines.add((start: start, text: line));
      start += line.length + 1;
    }
    return lines;
  }

  int placed(int offset) {
    var low = 0;
    var high = _moves.length;
    while (low + 1 < high) {
      final middle = (low + high) >> 1;
      _moves[middle].from <= offset ? low = middle : high = middle;
    }
    final (:from, to: target, :change) = _moves[low];
    final (:start, :removed, :inserted) = change;
    final at = offset - from;
    final moved = at <= start
        ? at
        : at < start + removed.length
        ? start + inserted.length
        : at + inserted.length - removed.length;
    return (target + moved).clamp(0, to.length);
  }

  void _add(int start, int end) {
    if (start < end) added.add(TextRange(start: start, end: end));
  }

  void _move(int from, String old, int to, String now) {
    final change = old == now ? _still : _whole(old, now);
    _moves.add((from: from, to: to, change: change));
    _add(to + change.start, to + change.start + change.inserted.length);
  }

  (int, int) _follow(
    int line,
    int place, {
    required bool Function(int line) gone,
    required bool Function(int place) came,
  }) {
    final (start: from, text: old) = _old[line++];
    final (start: to, text: now) = _new[place++];
    var cut = 0;
    if (now.startsWith(old)) {
      _moves.add((from: from, to: to, change: _still));
      cut = old.length;
      while (line < _old.length &&
          gone(line) &&
          now.startsWith(_old[line].text, cut)) {
        _moves.add((from: _old[line].start, to: to + cut, change: _still));
        cut += _old[line++].text.length;
      }
      _add(to + cut, to + now.length);
      return (line, place);
    }
    _move(from, old, to, now);
    if (!old.startsWith(now)) return (line, place);
    cut = now.length;
    while (cut < old.length && place < _new.length && came(place)) {
      final (:start, :text) = _new[place];
      final rest = old.substring(cut);
      if (!rest.startsWith(text) && !text.startsWith(rest)) break;
      final kept = min(rest.length, text.length);
      if (kept > 0) {
        _moves.add((
          from: from + cut + 1,
          to: start + 1,
          change: (
            start: kept - 1,
            removed: rest.substring(kept),
            inserted: '',
          ),
        ));
      }
      _add(start - 1, start);
      _add(start + kept, start + text.length);
      cut += kept;
      place++;
    }
    return (line, place);
  }

  void _match(int line, int lines, int place, int places) {
    while (line < lines &&
        place < places &&
        _old[line].text == _new[place].text) {
      _pair(line++, place++);
    }
    var alike = 0;
    while (line < lines - alike &&
        place < places - alike &&
        _old[lines - 1 - alike].text == _new[places - 1 - alike].text) {
      alike++;
    }
    lines -= alike;
    places -= alike;
    for (final (nextLine, nextPlace) in _common(line, lines, place, places)) {
      _replace(line, nextLine, place, nextPlace);
      _pair(nextLine, nextPlace);
      (line, place) = (nextLine + 1, nextPlace + 1);
    }
    _replace(line, lines, place, places);
    for (var i = 0; i < alike; i++) {
      _pair(lines + i, places + i);
    }
  }

  void _pair(int line, int place) => _move(
    _old[line].start,
    _old[line].text,
    _new[place].start,
    _new[place].text,
  );

  Iterable<(int, int)> _common(
    int line,
    int lines,
    int place,
    int places,
  ) sync* {
    final height = lines - line;
    final width = places - place + 1;
    if (height == 0 || width == 1 || height * width > _mostCells) return;
    final most = Int32List((height + 1) * width);
    for (var row = height - 1; row >= 0; row--) {
      for (var column = width - 2; column >= 0; column--) {
        final at = row * width + column;
        most[at] = _old[line + row].text == _new[place + column].text
            ? most[at + width + 1] + 1
            : max(most[at + width], most[at + 1]);
      }
    }
    var (row, column) = (0, 0);
    while (row < height && column < width - 1) {
      final at = row * width + column;
      if (_old[line + row].text == _new[place + column].text) {
        yield (line + row++, place + column++);
      } else {
        most[at + width] >= most[at + 1] ? row++ : column++;
      }
    }
  }

  void _replace(int line, int lines, int place, int places) {
    if (line == lines) {
      if (place == places) return;
      final end = _new[places - 1];
      return _add(
        _new[place].start - (place == 0 ? 0 : 1),
        min(to.length, end.start + end.text.length + (place == 0 ? 1 : 0)),
      );
    }
    if (lines - line == places - place) {
      for (var i = 0; line + i < lines; i++) {
        _pair(line + i, place + i);
      }
      return;
    }
    String text(String all, List<_Line> lines, int first, int end) =>
        first == end
        ? ''
        : all.substring(
            lines[first].start,
            lines[end - 1].start + lines[end - 1].text.length,
          );
    _move(
      _old[line].start,
      text(from, _old, line, lines),
      place < _new.length ? _new[place].start : to.length,
      text(to, _new, place, places),
    );
  }
}
