part of 'rich_field.dart';

extension on RichFieldState {
  Future<void> _paste(SelectionChangedCause cause) async {
    final plainly = widget.keys.plain;
    final Pasted read;
    try {
      read = await readClipboard();
    } on PlatformException {
      return;
    }
    final field = _field;
    if (field == null ||
        !field.value.selection.isValid ||
        read.files.isNotEmpty ||
        read.image != null) {
      return;
    }
    final raw = read.text ?? '';
    if (raw.isEmpty) return;
    final kept = widget.keys.withoutKeys(raw);
    if (kept == null) return;
    final text = kept
        .replaceFirst(RegExp('^\uFEFF'), '')
        .replaceAll(RegExp('\r\n?'), '\n');
    final value = field.value;
    final range = value.selection;
    final written = plainly
        ? text
        : _draft.pasted(value, withPastedLinks(text, read.html), text);
    field.history.single(() {
      _draft.asPasted(() => field.replace(range, written, cause));
      if (plainly || !written.contains('\n')) return;
      final line = _draft.lines.lineAt(range.start);
      if (!_draft.kinds[line].list) return;
      final next = _draft.renumbered(field.value, range.start);
      if (next != null) _write(next, cause);
    });
  }
}
