import 'dart:ui' as ui;

import 'package:flutter/widgets.dart' show StringCharacters;

import 'css_break_kind.dart';

const _space = 0x20;
final _afterQuestion = '!"\'),./:;?]}'.runes.toSet();
final _afterHyphen = r'!$),./:;?]}'.runes.toSet();
final _brackets = '(<[{'.runes.toSet();
final _beforeBracket = r'!"#%&)*+,.:;=>\]|}~'.runes.toSet();
final _small = 'ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶーㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿｧｨｩｪｫｬｭｮｯｰ'.runes
    .toSet();

bool isBlank(int char) => char == _space || char == 0x09;

bool widens(int char) => isBlank(char) || char == 0xa0;

bool _hangs(int char) => _marks.hasMatch(.fromCharCode(char));

final _marks = RegExp(r'[\p{Mn}\p{Mc}]', unicode: true);

bool _tag(int char) => char >= 0x1f1e6 && char <= 0x1f1ff;

final _spoken = RegExp(r'[\p{L}\p{N}\p{M}]', unicode: true);

bool _letters(int char) => _spoken.hasMatch(.fromCharCode(char));

typedef Breaks = ({bool all, bool any, bool keep, bool strict, bool chinese});

const usual = (
  all: false,
  any: false,
  keep: false,
  strict: false,
  chinese: false,
);

bool breaksBetween(
  int before,
  int after, {
  int? earlier,
  int? next,
  bool word = false,
  Breaks by = usual,
}) {
  if (before == 0x200b) return true;
  if (isBlank(before)) return !isBlank(after);
  if (isBlank(after) || after == 0x200b) return false;
  if (_tag(before) && _tag(after)) return false;
  if (before == 0x200d) return false;
  if (!by.all && before < 0x7f && after < 0x7f) {
    return _ascii(before, after, earlier);
  }
  final (old, young) = (_kind(before, by, led: true), _kind(after, by));
  final char = String.fromCharCode(before);
  if (_both(before, after, .complex)) return by.all || word;
  if (young == .mark || _hangs(after)) return false;
  if (by.keep &&
      old != .complex &&
      young != .complex &&
      _letters(before) &&
      _letters(after)) {
    return false;
  }
  if (by.all) {
    if (after == 0x201c && _letters(before) && kindOf(before) != .wide) {
      return false;
    }
    if (after == 0x2d || after == 0x7c) return _splits(before);
    if (before == 0x2b && kindOf(after) != .wide && _letters(after)) {
      return true;
    }
  }
  final start = earlier == null || isBlank(earlier);
  Break? near(int? code) => code == null ? null : _kind(code, by);
  bool far(int? code) => code != null && code >= 0x2e80;
  return switch ((old, young)) {
    (_, .close || .bracket || .infix || .slash) => false,
    (.glue || .open || .before, _) => false,
    (.after || .dash || .hyphen, .glue) => true,
    (_, .glue) => false,
    (_, .quote) when far(before) && far(next) => _enters.hasMatch(
      .fromCharCode(after),
    ),
    (.quote, _) when far(after) && far(earlier) => _leaves.hasMatch(char),
    (.quote, _) || (_, .quote) => false,
    (.pair, .pair) => false,
    (.dash || .hyphen, _) when start && after > 0x7f && _worded(after) => false,
    (_, .after || .dash || .hyphen) => false,
    (.dash || .hyphen, final kind)
        when near(earlier) == .hebrew && kind != .hebrew =>
      false,
    (.pair, _) || (_, .pair) => true,
    (.slash, .hebrew) => false,
    (.slash, .number) => near(earlier) != .number,
    (.close || .bracket, .prefix || .postfix) =>
      near(earlier) != .number || !_ends.hasMatch(char),
    (.hyphen || .infix, .number) => false,
    (
      .infix || .bracket || .prefix || .postfix,
      .letter || .hebrew || .complex,
    ) =>
      false,
    (.bracket || .prefix || .postfix, .number) => false,
    (.prefix || .postfix, .open) => next == null || kindOf(next) != .number,
    (.prefix, .wide) || (.wide, .postfix) => false,
    (.letter || .hebrew || .complex || .number, final kind) =>
      kind == .wide || kind == .before || _broad(after),
    _ => true,
  };
}

final _enters = RegExp(r'\p{Pi}', unicode: true);
final _ends = RegExp(r'[\p{Pe}、。，．]', unicode: true);
final _leaves = RegExp(r'\p{Pf}', unicode: true);

bool _broad(int char) => char >= 0x2e80 && kindOf(char) == .open;

bool _worded(int code) => switch (kindOf(code)) {
  .letter || .hebrew || .complex => true,
  _ => false,
};

bool _both(int one, int other, Break kind) =>
    kindOf(one) == kind && kindOf(other) == kind;

bool _splits(int before) => switch (kindOf(before)) {
  .letter ||
  .hebrew ||
  .number ||
  .complex ||
  .bracket ||
  .infix ||
  .slash ||
  .hyphen ||
  .after ||
  .postfix => true,
  .prefix => before < 0x7f,
  .close => _ends.hasMatch(.fromCharCode(before)) || before < 0x7f,
  _ => false,
};

Break _kind(int code, Breaks by, {bool led = false}) {
  if (by.chinese && !by.strict) {
    if (code == 0x201c) return .open;
    if (code == 0x201d) return .close;
    if (code == 0x301c || code == 0x30a0) {
      return led ? .close : .wide;
    }
  }
  if (by.strict && _small.contains(code)) return .close;
  final kind = kindOf(code);
  final spoken = switch (kind) {
    .letter || .hebrew || .number => true,
    .complex => led,
    _ => false,
  };
  return by.all && spoken ? .wide : kind;
}

const _linkers = {0x094d, 0x09cd, 0x0acd, 0x0b4d, 0x0c4d, 0x0d4d};

bool breaksAt(
  List<int> codes,
  int at, {
  Set<int> words = const {},
  Breaks by = usual,
}) {
  if (by.any) {
    final (before, after) = (codes[at - 1], codes[at]);
    return after != 0x20 &&
        after != 0x09 &&
        kindOf(after) != .mark &&
        before != 0x200d &&
        !_linkers.contains(before) &&
        !_both(before, after, .pair);
  }
  if (by.all && _linkers.contains(codes[at - 1])) return false;
  var last = at - 1;
  while (last > 0 && kindOf(codes[last]) == .mark && codes[last] != 0x200d) {
    last--;
  }
  if (isBlank(codes[last]) && last < at - 1) last = at - 1;
  return breaksBetween(
    codes[last],
    codes[at],
    earlier: last > 0 ? codes[last - 1] : null,
    next: at + 1 < codes.length ? codes[at + 1] : null,
    word: words.contains(at),
    by: by,
  );
}

Set<int> insideLetters(List<int> codes) {
  if (!codes.any((code) => code >= 0x300)) return const {};
  final inside = <int>{};
  var at = 0;
  for (final letter in String.fromCharCodes(codes).characters) {
    final end = at + letter.runes.length;
    while (++at < end) {
      if (!isBlank(codes[at - 1])) inside.add(at);
    }
  }
  return inside;
}

Set<int> wordsIn(List<int> codes) {
  if (!codes.any((code) => kindOf(code) == .complex)) return const {};
  final builder = ui.ParagraphBuilder(ui.ParagraphStyle())
    ..addText(.fromCharCodes(codes));
  final paragraph = builder.build()
    ..layout(const ui.ParagraphConstraints(width: .infinity));
  final starts = <int>{};
  var at = 0;
  for (final (index, code) in codes.indexed) {
    if (kindOf(code) == .complex &&
        paragraph.getWordBoundary(ui.TextPosition(offset: at)).start == at) {
      starts.add(index);
    }
    at += code > 0xffff ? 2 : 1;
  }
  paragraph.dispose();
  return starts;
}

bool _digit(int char) => char >= 0x30 && char <= 0x39;

bool _letter(int char) => (char | 0x20) >= 0x61 && (char | 0x20) <= 0x7a;

bool _ascii(int before, int after, int? earlier) {
  if (before == 0x3f) return !_afterQuestion.contains(after);
  if (before == 0x2d && _digit(after)) {
    return earlier != null && (_digit(earlier) || _letter(earlier));
  }
  if (before == 0x2d) return !_afterHyphen.contains(after);
  return _brackets.contains(after) && _beforeBracket.contains(before);
}
