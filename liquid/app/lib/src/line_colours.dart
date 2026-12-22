import 'package:flutter/foundation.dart';

import 'editing/lines.dart';
import 'highlight.dart';

class LineColours {
  LineColours(String language) : _lexer = CodeLexer.of(language);

  final CodeLexer? _lexer;
  var _open = <int>[];

  @visibleForTesting
  int linesRead = 0;

  void follow(Lines lines, LineSplice? splice) {
    final lexer = _lexer;
    if (lexer == null) return;
    if (splice == null)
      _open = List.filled(lines.count, CodeLexer.none, growable: true);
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
}
