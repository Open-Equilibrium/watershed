part of 'rich_draft.dart';

extension on RichDraft {
  bool _hidden(int line) =>
      (kinds[line].kind == LineKind.opening ||
          kinds[line].kind == LineKind.closing) &&
      kinds.blockAt(line) != null;

  TextRange? _aboveNext(TextSelection selection, String typed) {
    final TextSelection(:start, :end) = selection;
    final line = _lines.lineAt(start);
    var next = _lines.lineAt(end);
    if (next == line || end > _lines.startOf(next) + kinds[next].lead) {
      return null;
    }
    final block = kinds.blockAt(next)?.first;
    var hidden =
        kinds[next].lead > 0 ||
        _hidden(next) ||
        block != null && block != kinds.blockAt(line)?.first;
    while (next - 1 > line && _hidden(next - 1)) {
      next--;
      hidden = true;
    }
    final above = TextRange(start: start, end: _lines.endOf(next - 1));
    final lead = kinds[line].lead;
    final whole = start <= _lines.startOf(line) + lead;
    if (typed.isNotEmpty && typed != '\n') {
      return whole || hidden && !above.isCollapsed ? above : null;
    }
    if (!above.isCollapsed) return hidden || whole && lead > 0 ? above : null;
    if (!whole || !hidden) return null;
    return kinds[line].inCode
        ? above
        : TextRange(start: _lines.startOf(line), end: _lines.startOf(next));
  }

  ({TextEditingValue old, TextEditingValue next})? _keepingNext(
    TextEditingValue old,
    TextEditingValue next,
  ) {
    final selection = old.selection;
    if (!selection.isValid || selection.isCollapsed) return null;
    final range = insertedRange(old, next);
    final after = next.text.length - (old.text.length - selection.end);
    if (range.start != selection.start || range.end != after) return null;
    var typed = range.textInside(next.text);
    final replaced = _aboveNext(selection, typed);
    if (replaced == null) return null;
    final open = _pasting ? typed.lastIndexOf('\n') : -1;
    if (open >= 0) {
      final last = typed.substring(open + 1);
      if (MarkdownLine.of(last).lead == last.length) {
        typed = typed.substring(0, open);
      }
    }
    return (
      old: old.copyWith(
        selection: TextSelection(
          baseOffset: replaced.start,
          extentOffset: replaced.end,
        ),
      ),
      next: next.copyWith(
        text: old.text.replaceRange(replaced.start, replaced.end, typed),
        selection: next.composing.isValid
            ? next.selection
            : TextSelection.collapsed(offset: replaced.start + typed.length),
      ),
    );
  }
}
