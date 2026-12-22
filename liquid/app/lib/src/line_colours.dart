import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'editing/line_look.dart';
import 'editing/lines.dart';
import 'highlight.dart';
import 'theme/theme.dart';

class LineColours {
  LineColours(String language) : _lexer = CodeLexer.of(language);

  final CodeLexer? _lexer;
  var _open = <int>[];

  @visibleForTesting
  int linesRead = 0;

  void follow(Lines lines, LineSplice? splice) {
    final lexer = _lexer;
    if (lexer == null) return;
    if (splice == null) {
      _open = List.filled(lines.count, CodeLexer.none, growable: true);
    }
    final (:line, :removed, :added) =
        splice ?? (line: 0, removed: 0, added: lines.count - 1);
    if (splice != null) {
      _open.replaceRange(
        line + 1,
        line + 1 + removed,
        Iterable.generate(added, (_) => CodeLexer.none),
      );
    }
    var open = _open[line];
    for (var at = line; at + 1 < lines.count; at++) {
      linesRead++;
      open = lexer.after(lines.shown(at), open);
      if (at >= line + added && _open[at + 1] == open) return;
      _open[at + 1] = open;
    }
  }

  List<CodeRun> of(Lines lines, int line) =>
      _lexer?.line(lines.shown(line), _open[line]).runs ?? const [];

  List<LinePiece> pieces(BuildContext context, Lines lines, int line) {
    final ws = context.ws;
    final pieces = <LinePiece>[];
    var at = 0;
    for (final (:start, :end, :tone) in of(lines, line)) {
      if (start > at) pieces.add(LinePiece(start - at));
      pieces.add(
        LinePiece(end - start, TextStyle(color: codeColour(ws, tone))),
      );
      at = end;
    }
    return pieces;
  }
}

List<LinePiece> replaced(
  List<LinePiece> pieces,
  TextRange range,
  LinePiece Function(LinePiece piece) by,
) {
  final result = <LinePiece>[];
  var at = 0;
  void put(LinePiece piece, int length, {bool change = false}) {
    if (length <= 0) return;
    final cut = LinePiece(length, piece.style);
    result.add(change ? by(cut) : cut);
  }

  for (final piece in [...pieces, LinePiece(range.end)]) {
    final end = at + piece.length;
    if (piece.whole || end <= range.start || at >= range.end) {
      result.add(piece);
    } else {
      put(piece, range.start - at);
      put(
        piece,
        math.min(end, range.end) - math.max(at, range.start),
        change: true,
      );
      put(piece, end - range.end);
    }
    at = end;
  }
  return result;
}
