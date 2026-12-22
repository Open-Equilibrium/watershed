part of 'rich_draft.dart';

const _pairs = {
  '(': ')',
  '[': ']',
  '{': '}',
  "'": "'",
  '"': '"',
  '“': '”',
  '`': '`',
  '<': '>',
  '«': '»',
  '*': '*',
  '_': '_',
};

final _unfinishedItem = RegExp(r'^[ \t]*-[ \t]+(?:\[(?:[ xX]\]?)?)?$');
final _spacedMarker = RegExp(r'^[ \t]*(?:[-*+]|\d{1,9}[.)]|>|#{1,6})[ \t]$');
final _starRule = RegExp(r'^(?:\*{3}|_{3})\s$');
final _spacedFence = RegExp(r'^(?:`{3}|~{3})[a-z]*\s$');

extension on RichDraft {
  bool _standsApart(int line) =>
      line > 0 &&
      _blank(line) &&
      (kinds[line - 1].list || kinds[line - 1].kind == LineKind.quote);

  TextEditingValue? _written(
    TextEditingValue old,
    TextEditingValue next,
    TextRange replaced,
    String typed,
    ({String text, int caret, Set<InlineMark> marks})? carried,
  ) {
    if (!old.selection.isCollapsed && _pairs.containsKey(typed)) {
      final surrounded = _surrounded(old, typed);
      if (surrounded != null) return surrounded;
    }
    if (kinds.codeHolds(_lines, replaced.start)) return null;
    final line = _lines.lineAt(replaced.start);
    if (_lines.lineAt(replaced.end) != line) return null;
    final marked = replaced.isCollapsed
        ? _marked(line, replaced.start, typed, carried)
        : null;
    return _typed(marked ?? next, line, typed, apart: _standsApart(line));
  }

  TextEditingValue? _marked(
    int line,
    int offset,
    String typed,
    ({String text, int caret, Set<InlineMark> marks})? carried,
  ) {
    final lead = kinds[line].lead;
    final start = _lines.startOf(line) + lead;
    if (offset < start) return null;
    final content = _lines.shown(line).substring(lead);
    final column = offset - start;
    final whole = _wholeIn(line, lead);
    final blank = typed.trim().isEmpty;
    Set<InlineMark> marks;
    if (carried != null &&
        carried.caret == offset &&
        carried.text == _lines.text) {
      marks = carried.marks;
    } else {
      final piece = blank ? pieceAt(content, column, whole) : null;
      if (piece == null || piece.marks.isEmpty || piece.end != column) {
        return null;
      }
      marks = piece.marks;
    }
    if (blank && marks.contains(InlineMark.code)) return null;
    final (before, after) = splitRuns(content, column, whole);
    final runs = [...before, (text: typed, marks: marks), ...after];
    final source = InlineSource.of(runs);
    if (!source.holds(runs)) return null;
    final caret = start + source.ends[before.length];
    final text = _lines.text.replaceRange(
      start,
      start + content.length,
      source.text,
    );
    if (blank) _carried = (text: text, caret: caret, marks: marks);
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
    );
  }

  TextEditingValue? _surrounded(TextEditingValue old, String typed) {
    final TextSelection(:start, :end) = old.selection;
    final line = _lines.lineAt(start);
    if (_lines.lineAt(end) != line) return null;
    final from = _lines.startOf(line);
    final (first, last) = (start - from, end - from);
    final code = kinds.codeHolds(_lines, start);
    final text = _lines.shown(line);
    if (!code) {
      if (first < kinds[line].lead) return null;
      final chips = chipsOf(line);
      if (chips.any(
        (chip) =>
            first < chip.end && last > chip.start ||
            chip.kind == PromptChipKind.file &&
                (first < chip.start && last == chip.start ||
                    first == chip.end && last > chip.end),
      )) {
        return null;
      }
      final lead = kinds[line].lead;
      final styled = inlineMarkdown(text.substring(lead), _wholeIn(line, lead))
          .any(
            (piece) =>
                piece.marks.isNotEmpty &&
                piece.start + lead < last &&
                piece.end + lead > first,
          );
      if (styled) return null;
    }
    final open = !code && typed == '_' ? '*' : typed;
    final close = !code && typed == '_' ? '*' : _pairs[typed]!;
    return TextEditingValue(
      text: old.text.replaceRange(
        start,
        end,
        '$open${old.text.substring(start, end)}$close',
      ),
      selection: TextSelection(
        baseOffset: old.selection.baseOffset + open.length,
        extentOffset: old.selection.extentOffset + open.length,
      ),
    );
  }

  TextEditingValue _committed(TextEditingValue value, int? apart) {
    final caret = value.selection.extentOffset;
    if (caret <= 0) return value;
    final line = _lines.lineAt(caret);
    if (kinds.codeHolds(_lines, caret) || caret == _lines.startOf(line)) {
      return value;
    }
    final before = value.text.substring(_lines.startOf(line), caret);
    final settled = _typed(
      value,
      line,
      before.characters.last,
      apart: apart == line,
    );
    if (settled.text == value.text) {
      final holds = _holds;
      _holds = null;
      for (final MapEntry(key: line, value: hold) in (holds ?? {}).entries) {
        kinds.hold(line, hold, _lines);
      }
      _redrawn();
    }
    return settled;
  }

  TextEditingValue _typed(
    TextEditingValue value,
    int line,
    String typed, {
    required bool apart,
  }) {
    final text = value.text;
    final caret = value.selection.extentOffset;
    final start = _lines.startOf(line);
    final found = text.indexOf('\n', caret);
    final end = found < 0 ? text.length : found;
    final body = text.substring(start, end);
    final column = caret - start;
    final now = MarkdownLine.of(body);
    final was = kinds[line].kind;
    if (was != LineKind.prose) return value;
    final held = kinds.holdOf(line);
    TextEditingValue moved(LineHold? hold) {
      final separate = apart && body.trim().isNotEmpty;
      _holds = {if (separate) line: null, separate ? line + 1 : line: hold};
      if (!separate) return value;
      return TextEditingValue(
        text: text.replaceRange(start, start, '\n'),
        selection: TextSelection.collapsed(offset: caret + 1),
      );
    }

    if (now.kind == LineKind.prose) return moved(null);
    if (held == LineHold.kept &&
        now.lead > 0 &&
        column - typed.length >= now.lead) {
      return moved(LineHold.kept);
    }
    if (!_converts(now, body, column)) {
      return moved(held ?? LineHold.waiting);
    }
    final converted = _convertedLine(text, line, body, column, now);
    _converted = switch (now.kind) {
      LineKind.rule || LineKind.opening => null,
      _ => (
        text: converted.text,
        caret: converted.selection.extentOffset,
        line: _holds!.keys.last,
      ),
    };
    return converted;
  }

  bool _converts(MarkdownLine now, String body, int column) {
    final before = body.substring(0, column);
    return switch (now.kind) {
      LineKind.bullet ||
      LineKind.task when now.marker == '-' => !_unfinishedItem.hasMatch(body),
      LineKind.bullet ||
      LineKind.ordered ||
      LineKind.quote ||
      LineKind.heading => _spacedMarker.hasMatch(before),
      LineKind.rule =>
        body[0] == '-' ? body == '---' : _starRule.hasMatch(before),
      LineKind.opening => _spacedFence.hasMatch(before),
      _ => true,
    };
  }

  TextEditingValue _convertedLine(
    String text,
    int line,
    String body,
    int column,
    MarkdownLine now,
  ) {
    var start = _lines.startOf(line);
    final end = start + body.length;
    final above = line == 0 ? null : kinds[line - 1];
    final underProse = above?.kind == LineKind.prose && !_blank(line - 1);
    switch (now.kind) {
      case LineKind.rule:
        final blank = body[0] == '-' && underProse;
        final rule = '${blank ? '\n' : ''}${body.trimRight()}';
        _holds = {blank ? line + 1 : line: null};
        return _applied(text, (
          start: start,
          end: end,
          text: end == text.length ? '$rule\n' : rule,
          caret: start + rule.length + 1,
        ));
      case LineKind.opening:
        final opening = body.substring(0, column).trimRight();
        final code = body.substring(column);
        _holds = {line: null};
        return _applied(text, (
          start: start,
          end: end,
          text: '$opening\n$code\n${now.fence}',
          caret: start + opening.length + 1,
        ));
      default:
        var at = line;
        var inserted = '';
        if (now.list &&
            line > 1 &&
            _lines.shown(line - 1).isEmpty &&
            kinds[line - 1].kind == LineKind.prose &&
            kinds[line - 2].list) {
          start = _lines.startOf(line - 1);
          at--;
        } else if (now.kind == LineKind.ordered &&
            underProse &&
            !now.startsAtOne) {
          inserted = '\n';
          at++;
        }
        _holds = {if (at > line) line: null, at: null};
        final joined = '$inserted$body';
        return _applied(text, (
          start: start,
          end: end,
          text: joined,
          caret: start + inserted.length + column,
        ));
    }
  }

  TextEditingValue? _emptied(
    TextEditingValue old,
    TextRange replaced,
    TextEditingValue next,
  ) {
    final line = _lines.lineAt(replaced.start);
    if (_lines.lineAt(replaced.end) != line ||
        kinds.codeHolds(_lines, replaced.start)) {
      return null;
    }
    final start = _lines.startOf(line);
    final body = _lines.shown(line);
    if (replaced.start == start && replaced.end == start + body.length) {
      if (line < 2 || !_blank(line - 1)) return null;
      final above = kinds[line - 2];
      if (!above.list && above.kind != LineKind.quote) return null;
      if (above.list) {
        var below = line + 1;
        while (below < _lines.count && _blank(below)) {
          below++;
        }
        if (below < _lines.count && kinds[below].kind == LineKind.prose) {
          return null;
        }
      }
      final from = _lines.startOf(line - 1);
      return _applied(next.text, (
        start: from,
        end: start,
        text: '',
        caret: from,
      ));
    }
    final lead = kinds[line].lead;
    if (replaced.start < start + lead) return null;
    final content = body.substring(lead);
    final whole = _wholeIn(line, lead);
    final from = replaced.start - start - lead;
    final to = replaced.end - start - lead;
    final piece = pieceAt(content, from, whole);
    if (piece == null ||
        piece.marks.isEmpty ||
        piece.start != from ||
        piece.end != to) {
      return null;
    }
    final (before, _) = splitRuns(content, from, whole);
    final (_, after) = splitRuns(content, to, whole);
    final source = InlineSource.of([...before, ...after]);
    return _applied(old.text, (
      start: start + lead,
      end: start + body.length,
      text: source.text,
      caret:
          start + lead + (before.isEmpty ? 0 : source.ends[before.length - 1]),
    ));
  }

  TextEditingValue? _entered(TextEditingValue old, TextRange replaced) {
    final line = _lines.lineAt(replaced.start);
    final below = _lines.lineAt(replaced.end);
    final gone = replaced.end - replaced.start;
    final text = old.text.replaceRange(replaced.start, replaced.end, '');
    final caret = replaced.start;
    final start = _lines.startOf(line);
    final block = kinds.blockAt(line);
    if (block != null && kinds.codeHolds(_lines, caret)) {
      final (:first, :last, :closed) = block;
      if (!kinds.codeHolds(_lines, replaced.end) || below > last) return null;
      final from = _lines.startOf(first + 1);
      final fence = kinds.fenceAt(first);
      final edit = enterInCode(
        text.substring(from, _lines.endOf(closed ? last - 1 : last) - gone),
        start: from,
        caret: caret,
        blockEnd: _lines.endOf(last) - gone,
        closed: closed,
        fence: fence,
      );
      final entered = _applied(text, edit);
      return edit.start == edit.end
          ? entered
          : kinds.narrowed(_lines, first, entered);
    }
    if (kinds[below].inCode && below != line) return null;
    final end = _lines.endOf(below) - gone;
    final body = text.substring(start, end);
    final now = kinds[line];
    final held = kinds.holdOf(line);
    if (now.kind == LineKind.opening || held != null) {
      if (MarkdownLine.opening(body) case (:final fence, info: _)
          when caret == end) {
        _holds = {line: null};
        final closed =
            line + 1 < _lines.count && kinds[line + 1].kind == LineKind.closing;
        return _applied(text, (
          start: caret,
          end: caret,
          text: closed ? '\n' : '\n\n$fence',
          caret: caret + 1,
        ));
      }
    }
    if (now.kind == LineKind.quote) {
      final lead = min(now.lead, body.length);
      if (body.substring(lead).trim().isEmpty) {
        return _applied(text, (start: start, end: end, text: '', caret: start));
      }
    }
    if (now.kind == LineKind.heading && caret <= start + now.lead) {
      return _applied(text, (
        start: start,
        end: start,
        text: '\n',
        caret: start + 1 + now.lead,
      ));
    }
    final lead = min(now.lead, body.length);
    final at = max(caret, start + lead);
    final whole = gone == 0 ? _wholeIn(line, lead) : const <Never>[];
    final content = body.substring(lead);
    final column = at - start - lead;
    final marks = pieceAt(content, column, whole)?.marks ?? const {};
    var split = text;
    var place = at;
    if (marks.isNotEmpty) {
      final (before, after) = splitRuns(content, column, whole);
      final left = InlineSource.of(before).text;
      split = text.replaceRange(
        start + lead,
        end,
        '$left${InlineSource.of(after).text}',
      );
      place = start + lead + left.length;
    }
    final TextEditingValue entered;
    if (now.kind == LineKind.quote) {
      entered = _applied(split, (
        start: place,
        end: place,
        text: '\n> ',
        caret: place + 3,
      ));
    } else {
      final listed = now.list || held == LineHold.waiting;
      final edit = listed ? continueList(split, place, nested: true) : null;
      if (held == LineHold.waiting && edit != null) _holds = {line: null};
      if (edit == null && marks.isEmpty) return null;
      entered = _applied(
        split,
        edit ?? (start: place, end: place, text: '\n', caret: place + 1),
      );
    }
    if (marks.isNotEmpty && !marks.contains(InlineMark.code)) {
      _carried = (
        text: entered.text,
        caret: entered.selection.extentOffset,
        marks: marks,
      );
    }
    return entered;
  }
}
