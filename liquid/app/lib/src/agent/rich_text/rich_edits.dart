part of 'rich_draft.dart';

extension RichEdits on RichDraft {
  TextEditingValue? backspaced(TextEditingValue value) {
    final caret = value.selection.extentOffset;
    if (!value.selection.isCollapsed || value.text != _lines.text) return null;
    if (_converted case (:final text, caret: final at, :final line)
        when at == caret && text == value.text) {
      _converted = null;
      kinds.hold(line, LineHold.kept, _lines);
      _redrawn();
      return value;
    }
    final line = _lines.lineAt(caret);
    final start = _lines.startOf(line);
    final now = kinds[line];
    if (kinds.blockAt(line) case (:final first, :final last, :final closed)) {
      final from = _lines.startOf(first + 1);
      if (caret != from) return null;
      return _applied(value.text, (
        start: _lines.startOf(first),
        end: _lines.endOf(last),
        text: value.text.substring(
          from,
          _lines.endOf(closed ? last - 1 : last),
        ),
        caret: _lines.startOf(first),
      ));
    }
    if (now.inCode || caret - start > now.lead) return null;
    final above = line == 0 ? null : kinds[line - 1];
    TextEditingValue bare({String before = '', String after = ''}) {
      final text = _lines.raw(line);
      final content = text.substring(min(now.lead, text.length));
      return _applied(value.text, (
        start: start,
        end: start + text.length,
        text: '$before$content$after',
        caret: start + before.length,
      ));
    }

    switch (now.kind) {
      case LineKind.heading:
        return bare();
      case LineKind.quote:
        return above?.kind == LineKind.quote ? null : bare();
      case LineKind.bullet || LineKind.ordered || LineKind.task:
        final edit = liftItem(value.text, caret);
        if (edit != null) return _applied(value.text, edit);
        final cut =
            line + 1 < _lines.count &&
            kinds[line + 1].kind == LineKind.ordered &&
            !kinds[line + 1].startsAtOne;
        final apart = above != null && above.list ? '\n' : '';
        return bare(before: apart, after: cut ? '\n' : '');
      case LineKind.prose when above?.kind == LineKind.rule:
        final rule = _lines.startOf(line - 1);
        return _applied(value.text, (
          start: rule,
          end: start,
          text: '',
          caret: rule,
        ));
      case LineKind.prose
          when above?.kind == LineKind.closing && codeLines(line - 1) != null:
        final code = _lines.endOf(line - 2);
        if (_lines.shown(line).isNotEmpty) {
          return value.copyWith(
            selection: TextSelection.collapsed(offset: code),
          );
        }
        return _applied(value.text, (
          start: start - 1,
          end: start,
          text: '',
          caret: code,
        ));
      default:
        return null;
    }
  }

  TextEditingValue? deleted(TextEditingValue value) {
    final caret = value.selection.extentOffset;
    if (!value.selection.isCollapsed || value.text != _lines.text) return null;
    final line = _lines.lineAt(caret);
    if (caret != _lines.endOf(line)) return null;
    if (kinds.blockAt(line) case (last: final last, :final closed, first: _)) {
      return line == (closed ? last - 1 : last) ? value : null;
    }
    if (line + 1 == _lines.count) return null;
    final below = kinds[line + 1];
    if (below.kind == LineKind.opening && codeLines(line + 1) != null) {
      return value;
    }
    if (below.kind != LineKind.rule) return null;
    return _applied(value.text, (
      start: caret,
      end: _lines.endOf(line + 1),
      text: '',
      caret: caret,
    ));
  }

  TextEditingValue? indented(TextEditingValue value, {required bool back}) {
    final TextEditingValue(:text, :selection) = value;
    if (!selection.isValid || text != _lines.text) return null;
    final first = _lines.lineAt(selection.start);
    final last = _lines.lineAt(selection.end);
    if (kinds.codeHolds(_lines, selection.start)) {
      if (!kinds.codeHolds(_lines, selection.end)) return value;
      if (selection.isCollapsed && !back) {
        return _applied(text, (
          start: selection.start,
          end: selection.start,
          text: '  ',
          caret: selection.start + 2,
        ));
      }
      final moved = [
        for (final code
            in text
                .substring(_lines.startOf(first), _lines.endOf(last))
                .split('\n'))
          back
              ? code.replaceFirst(RegExp('^(?:\t| {1,2})'), '')
              : code.trim().isEmpty
              ? code
              : '  $code',
      ];
      return _kept(value, first, last, moved.join('\n'));
    }
    if (selection.isCollapsed &&
        !back &&
        kinds[first].list &&
        !nests(text, selection.start)) {
      return value;
    }
    final edit = selection.isCollapsed && back
        ? liftItem(text, selection.start)
        : (back ? outdentList : indentList)(
            text,
            selection.start,
            selection.end,
          );
    if (edit == null) {
      return selection.isCollapsed && kinds[first].list ? value : null;
    }
    final next = _applied(text, edit);
    if (selection.isCollapsed) return next;
    final after = Lines(next.text);
    return next.copyWith(
      selection: TextSelection(
        baseOffset: max(
          after.startOf(first),
          after.endOf(first) - (_lines.endOf(first) - selection.start),
        ),
        extentOffset: edit.caret,
      ),
    );
  }

  TextEditingValue _kept(
    TextEditingValue value,
    int first,
    int last,
    String written,
  ) {
    final text = value.text.replaceRange(
      _lines.startOf(first),
      _lines.endOf(last),
      written,
    );
    final after = Lines(text);
    int moved(int offset) {
      final line = _lines.lineAt(offset);
      return max(
        after.startOf(line),
        after.endOf(line) - (_lines.endOf(line) - offset),
      );
    }

    final selection = value.selection;
    return TextEditingValue(
      text: text,
      selection: selection.copyWith(
        baseOffset: moved(selection.baseOffset),
        extentOffset: moved(selection.extentOffset),
      ),
    );
  }

  TextEditingValue? toggled(TextEditingValue value, InlineMark mark) {
    final TextEditingValue(:text, :selection) = value;
    if (!selection.isValid || text != _lines.text) return null;
    if (selection.isCollapsed) {
      final caret = selection.extentOffset;
      if (kinds.codeHolds(_lines, caret)) return null;
      final carried = _carried;
      final line = _lines.lineAt(caret);
      final lead = kinds[line].lead;
      final column = caret - _lines.startOf(line) - lead;
      if (column < 0) return null;
      final marks =
          carried != null && carried.caret == caret && carried.text == text
          ? carried.marks
          : pieceAt(
                  _lines.shown(line).substring(lead),
                  column,
                  _wholeIn(line, lead),
                )?.marks ??
                const {};
      _carried = (
        text: text,
        caret: caret,
        marks: marks.contains(mark)
            ? marks.difference({mark})
            : {...marks, mark},
      );
      return value;
    }
    final chosen = <({int line, List<InlineRun> runs, List<bool> picked})>[];
    for (
      var line = _lines.lineAt(selection.start);
      line <= _lines.lineAt(selection.end);
      line++
    ) {
      if (kinds[line].inCode) continue;
      final lead = kinds[line].lead;
      final content = _lines.raw(line).substring(lead);
      final start = _lines.startOf(line) + lead;
      final runs = <InlineRun>[];
      final picked = <bool>[];
      for (final piece in inlineMarkdown(content, _wholeIn(line, lead))) {
        final cuts = {
          piece.start,
          for (final edge in [selection.start - start, selection.end - start])
            if (edge > piece.start && edge < piece.end) edge,
          piece.end,
        }.toList();
        for (var at = 0; at + 1 < cuts.length; at++) {
          runs.add((
            text: content.substring(cuts[at], cuts[at + 1]),
            marks: piece.marks,
          ));
          picked.add(
            cuts[at] >= selection.start - start &&
                cuts[at + 1] <= selection.end - start,
          );
        }
      }
      if (picked.contains(true)) {
        chosen.add((line: line, runs: runs, picked: picked));
      }
    }
    bool styled(({int line, List<InlineRun> runs, List<bool> picked}) row) => [
      for (final (at, run) in row.runs.indexed)
        !row.picked[at] || run.text.trim().isEmpty || run.marks.contains(mark),
    ].every((has) => has);
    if (chosen.isEmpty) return null;
    final off = chosen.every(styled);
    var next = text;
    var from = 0;
    var to = 0;
    for (final (index, (:line, :runs, :picked)) in chosen.indexed) {
      final written = [
        for (final (at, (:text, :marks)) in runs.indexed)
          (
            text: text,
            marks: !picked[at]
                ? marks
                : off
                ? marks.difference({mark})
                : {...marks, mark},
          ),
      ];
      final source = InlineSource.of(written);
      if (!source.holds(written)) return null;
      final start =
          _lines.startOf(line) + kinds[line].lead + next.length - text.length;
      if (index == 0) from = start + source.starts[picked.indexOf(true)];
      to = start + source.ends[picked.lastIndexOf(true)];
      final length = _lines.raw(line).length - kinds[line].lead;
      next = next.replaceRange(start, start + length, source.text);
    }
    return TextEditingValue(
      text: next,
      selection: selection.baseOffset <= selection.extentOffset
          ? TextSelection(baseOffset: from, extentOffset: to)
          : TextSelection(baseOffset: to, extentOffset: from),
    );
  }

  String pasted(TextEditingValue value, String text, String raw) {
    if (value.text != _lines.text) return raw;
    final TextSelection(:start, :end) = value.selection;
    if (kinds.codeHolds(_lines, start)) return raw;
    final line = _lines.lineAt(start);
    final now = kinds[line];
    final column = start - _lines.startOf(line);
    final parts = text.split('\n');
    List<PromptChip> chipsIn(int part) =>
        promptChips(parts[part], last: false, isSkill: isSkill);
    final last = chipsIn(parts.length - 1).lastOrNull;
    if (parts.length == 1 && last == null && column >= now.lead) {
      final marks = pieceAt(
        _lines.shown(line).substring(now.lead),
        column - now.lead,
        _wholeIn(line, now.lead),
      )?.marks;
      if (marks != null && marks.isNotEmpty) return raw;
    }
    var written = last?.end == parts.last.length ? '$text ' : text;
    if (now.list && column <= now.lead && parts.length > 1) {
      written = _items(line, parts) ?? written;
    } else if (_standsApart(line) &&
        parts.first.trim().isNotEmpty &&
        MarkdownLine.of(parts.first).kind == LineKind.prose) {
      written = '\n$written';
    }
    final glued =
        chipsIn(0).firstOrNull?.start == 0 &&
        start > 0 &&
        value.text[start - 1].trim().isNotEmpty;
    return glued ? ' $written' : written;
  }

  String? _items(int line, List<String> parts) {
    final item = ListMarker.of(_lines.shown(line));
    if (item == null) return null;
    final markers = [for (final part in parts) ListMarker.of(part)];
    final first = markers.first;
    final same =
        first != null &&
        first.kind == item.kind &&
        [
          for (final (at, part) in parts.indexed)
            part.isEmpty || markers[at] != null,
        ].every((listed) => listed);
    final plain = parts.every(
      (part) => MarkdownLine.of(part).kind == LineKind.prose,
    );
    if (!same && !plain) return null;
    String marked(int at) {
      final part = parts[at];
      final marker = markers[at];
      if (marker == null) return '${item.next}$part';
      final indented = '${item.indent}$part';
      if (marker.kind != ListKind.ordered || item.kind != ListKind.ordered) {
        return indented;
      }
      final number = item.indent.length + marker.indent.length;
      return indented.replaceRange(
        number + marker.number.length,
        number + marker.number.length + 1,
        marker.width == first!.width ? item.delimiter : marker.delimiter,
      );
    }

    return [
      if (first == null) parts.first else parts.first.substring(first.end),
      for (var at = 1; at < parts.length; at++) marked(at),
    ].join('\n');
  }

  TextEditingValue? renumbered(TextEditingValue value, int offset) {
    final edit = renumberList(value.text, offset);
    if (edit == null) return null;
    final next = _applied(value.text, edit);
    final after = Lines(next.text);
    final caret = value.selection.extentOffset;
    final line = _lines.lineAt(caret);
    return next.copyWith(
      selection: TextSelection.collapsed(
        offset: after.endOf(line) - (_lines.endOf(line) - caret),
      ),
    );
  }

  TextEditingValue? below(TextEditingValue value) {
    if (value.text != _lines.text) return null;
    final last = kinds[_lines.count - 1].kind;
    final line = _lines.lineAt(value.selection.extentOffset);
    final leaves =
        last == LineKind.rule && line < _lines.count - 1 ||
        last == LineKind.closing && codeLines(line) != null;
    if (!leaves) return null;
    return _applied(value.text, (
      start: value.text.length,
      end: value.text.length,
      text: '\n',
      caret: value.text.length + 1,
    ));
  }
}
