import 'package:flutter/widgets.dart' show StringCharacters;

import 'css_box.dart';
import 'css_break.dart';
import 'css_inline.dart';
import 'css_shape.dart';

final _stretching = RegExp(
  '[\u02c7\u02ca\u02cb\u02d9\u2020\u2021\u2030\u203b\u203c\u2042\u2047-\u2049'
  '\u2051\u2100\u2103\u2105\u2109\u210a\u2113\u2116\u2121\u212b\u213b'
  '\u2150-\u2152\u2156-\u215a\u2160-\u216b\u2170-\u217b\u217f\u2189\u2194'
  '\u2195\u2307\u2312\u231a\u231b\u23be-\u23cc\u23ce\u23e9-\u23ec\u23f0\u23f3'
  '\u2423\u2460-\u2492\u249c-\u24ff\u25a0-\u25a2\u25aa\u25ab\u25b1-\u25b3'
  '\u25b6\u25b7\u25bc\u25bd\u25c0\u25c1\u25c6\u25c7\u25c9\u25cb\u25cc'
  '\u25ce-\u25d3\u25e2-\u25e6\u25ef\u25fd\u25fe\u2600-\u2603\u2605\u2606\u260e'
  '\u2614-\u2617\u261d\u2620\u2640\u2642\u2648-\u2653\u2660-\u266f'
  '\u2672-\u267d\u267f\u2693\u2695\u2696\u26a0\u26a1\u26a7\u26aa\u26ab\u26bd'
  '\u26be\u26c4\u26c5\u26ce\u26d3\u26d4\u26ea\u26f2\u26f3\u26f5\u26f9\u26fa'
  '\u26fd\u2705\u2708\u270a-\u270d\u2713\u271a\u2728\u273f\u2740\u2744\u274c'
  '\u274e\u2753-\u2757\u2763\u2764\u2776-\u277f\u2795-\u2797\u27a1\u27b0\u27bf'
  '\u2b1a-\u2b1c\u2b50\u2b55\u2e80-\u3029\u3031-\u312f\u3190-\u31ef'
  '\u3200-\u9fff\uf900-\ufad9\ufe10-\ufe12\ufe19-\ufe6b\uff01-\uff0c'
  '\uff0e-\uff1a\uff1d\uff1f-\uff9d\uffa1-\uffee\u{16fe0}-\u{18aff}'
  '\u{1b000}-\u{1b2fb}\u{1f004}\u{1f0cf}\u{1f100}\u{1f110}-\u{1f129}'
  '\u{1f130}-\u{1f149}\u{1f150}-\u{1f169}\u{1f170}-\u{1f189}\u{1f18e}'
  '\u{1f191}-\u{1f19a}\u{1f1e6}-\u{1f6fc}\u{1f7e0}-\u{1f7f0}'
  '\u{1f900}-\u{1f9ff}\u{1fa70}-\u{1faf8}\u{20000}-\u{3ffff}]',
  unicode: true,
);

bool stretches(String text) => text.startsWith(_stretching);

int gapsIn(String text) {
  final letters = text.characters;
  return stretches(text)
      ? letters.length
      : letters.where((letter) => isBlank(letter.codeUnitAt(0))).length;
}

bool _blank(Unit unit) => unit.width == 0;

List<Unit> stretched(List<Piece> pieces, List<Unit> units, TextShaper shaper) {
  String textOf(Unit unit) => pieces[unit.piece].kind == PieceKind.text
      ? pieces[unit.piece].text.substring(unit.from, unit.to)
      : '';
  if (!units.any((unit) => textOf(unit).contains(_stretching))) return units;
  final made = <Unit>[];
  var after = true;
  for (final unit in units) {
    final piece = pieces[unit.piece];
    if (piece.kind != PieceKind.text || unit.tab || unit.forced) {
      if (piece.kind == PieceKind.atomic) after = false;
      made.add(unit);
      continue;
    }
    final parts = <String>[];
    for (final letter in textOf(unit).characters) {
      if (parts.isNotEmpty && stretches(parts.last) == stretches(letter)) {
        parts.last += letter;
      } else {
        parts.add(letter);
      }
    }
    final shaped = shaper.shape(piece.text, piece.style);
    var (from, rest) = (unit.from, unit.width);
    for (final (index, part) in parts.indexed) {
      final (to, last) = (from + part.length, index == parts.length - 1);
      final width = last ? rest : shaped.between(from, to);
      final wide = stretches(part);
      made.add(
        unit.piecemeal(
          from,
          to,
          width,
          last: last,
          lead: wide && !after ? 1 : 0,
          gaps: gapsIn(last && unit.hangs ? part.trimRight() : part),
        ),
      );
      after = wide || isBlank(part.codeUnitAt(part.length - 1));
      (from, rest) = (to, rest - width);
    }
  }
  final end = made.lastIndexWhere((unit) => textOf(unit).isNotEmpty);
  if (stretches(textOf(made[end])) && made.skip(end + 1).every(_blank)) {
    final unit = made[end];
    made[end] = unit.piecemeal(
      unit.from,
      unit.to,
      unit.width,
      last: true,
      lead: unit.lead,
      gaps: unit.gaps! - 1,
    );
  }
  return made;
}
