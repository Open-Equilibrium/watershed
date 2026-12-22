import 'dart:async';

import 'package:flutter/services.dart';

import 'lines.dart';

typedef _Step = ({
  List<TextChange> changes,
  TextSelection before,
  TextSelection after,
});

enum _Kind { insertion, deletion, replacement }

class LineHistory {
  LineHistory({
    this.together = const Duration(milliseconds: 500),
    this.byKind = false,
  });

  final Duration together;
  final bool byKind;
  final _done = <_Step>[];
  final _undone = <_Step>[];
  Timer? _open;
  _Kind? _kind;
  var _composing = false;
  var _single = false;
  String? _text;

  bool get canUndo => _done.isNotEmpty;
  bool get canRedo => _undone.isNotEmpty;

  void open(String text) {
    if (_text != null && _text != text) clear();
    _text = text;
  }

  void seal() {
    _open?.cancel();
    _open = null;
    _composing = false;
  }

  void endComposition() => _composing = false;

  void single(void Function() edits) {
    seal();
    _single = true;
    try {
      edits();
    } finally {
      _single = false;
      seal();
    }
  }

  void clear() {
    seal();
    _done.clear();
    _undone.clear();
  }

  void record(
    TextChange change,
    TextEditingValue before,
    TextEditingValue now,
  ) {
    _undone.clear();
    final last = _done.lastOrNull;
    final kind = change.removed.isEmpty
        ? _Kind.insertion
        : change.inserted.isEmpty
        ? _Kind.deletion
        : _Kind.replacement;
    final joins =
        _composing ||
        _open != null &&
            (_single || !byKind || kind == _kind && kind != _Kind.replacement);
    if (last != null && joins) {
      _done.last = (
        changes: _joined(last.changes, change),
        before: last.before,
        after: now.selection,
      );
    } else {
      _open?.cancel();
      _open = null;
      _kind = kind;
      _done.add((
        changes: [change],
        before: before.selection,
        after: now.selection,
      ));
    }
    _composing = now.composing.isValid && !now.composing.isCollapsed;
    if (byKind) _open?.cancel();
    if (byKind || _open == null) {
      _open = Timer(together, () => _open = null);
    }
    _text = now.text;
  }

  static List<TextChange> _joined(List<TextChange> changes, TextChange next) {
    final last = changes.last;
    final end = last.start + last.inserted.length;
    if (next.start + next.removed.length == end && next.start >= last.start) {
      final kept = next.start - last.start;
      return [
        ...changes.take(changes.length - 1),
        (
          start: last.start,
          removed: last.removed,
          inserted: last.inserted.substring(0, kept) + next.inserted,
        ),
      ];
    }
    if (last.inserted.isEmpty &&
        next.inserted.isEmpty &&
        next.start + next.removed.length == last.start) {
      return [
        ...changes.take(changes.length - 1),
        (start: next.start, removed: next.removed + last.removed, inserted: ''),
      ];
    }
    return [...changes, next];
  }

  TextEditingValue? undo(String text) {
    if (_done.isEmpty) return null;
    final step = _close(_done, _undone);
    for (final change in step.changes.reversed) {
      text = text.replaceRange(
        change.start,
        change.start + change.inserted.length,
        change.removed,
      );
    }
    _text = text;
    return TextEditingValue(text: text, selection: step.before);
  }

  TextEditingValue? redo(String text) {
    if (_undone.isEmpty) return null;
    final step = _close(_undone, _done);
    for (final change in step.changes) {
      text = text.replaceRange(
        change.start,
        change.start + change.removed.length,
        change.inserted,
      );
    }
    _text = text;
    return TextEditingValue(text: text, selection: step.after);
  }

  _Step _close(List<_Step> from, List<_Step> to) {
    seal();
    final step = from.removeLast();
    to.add(step);
    return step;
  }

  void dispose() => seal();
}

class NoLineHistory extends LineHistory {
  @override
  void record(
    TextChange change,
    TextEditingValue before,
    TextEditingValue now,
  ) {}
}
