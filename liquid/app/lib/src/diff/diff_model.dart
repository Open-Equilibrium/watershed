import 'dart:collection';
import 'dart:math' as math;

import '../rust/api/diff_lines.dart';
import '../rust/api/events.dart';

class const FileRow({
  required final String name,
  required final int depth,
  required final String folder,
  final String? path,
  final BridgeFileChange? change,
});

List<FileRow> fileTree(
  List<BridgeFileChange> changes, {
  Iterable<String> unchanged = const [],
}) {
  final root = _Folder('');
  for (final (path, shown, change) in [
    for (final change in changes) (change.path, change.shown, change),
    for (final path in unchanged) (path, path, null),
  ]) {
    final parts = shown.split('/');
    var folder = root;
    for (final part in parts.take(parts.length - 1)) {
      folder = folder.folders.putIfAbsent(
        part,
        () => _Folder(folder.path.isEmpty ? part : '${folder.path}/$part'),
      );
    }
    folder.files[parts.last] = (path: path, change: change);
  }
  final rows = <FileRow>[];
  void visit(_Folder folder, int depth) {
    for (final name in folder.folders.keys.toList()..sort()) {
      final child = folder.folders[name]!;
      rows.add(FileRow(name: name, depth: depth, folder: child.path));
      visit(child, depth + 1);
    }
    for (final name in folder.files.keys.toList()..sort()) {
      rows.add(
        FileRow(
          name: name,
          depth: depth,
          folder: folder.path,
          path: folder.files[name]!.path,
          change: folder.files[name]!.change,
        ),
      );
    }
  }

  visit(root, 0);
  return rows;
}

class _Folder(final String path) {
  final folders = <String, _Folder>{};
  final files = <String, ({String path, BridgeFileChange? change})>{};
}

enum DiffKind() {
  hunk,
  context,
  added,
  removed,
}

class const DiffLine(
  final DiffKind kind,
  final String text, {
  final int index = 0,
  final int? oldNumber,
  final int? newNumber,
});

class DiffLines(final BridgeDiffLines _packed) extends ListBase<DiffLine> {
  static final empty = DiffLines(
    .new(
      text: '',
      ends: .new(0),
      before: .new(0),
      after: .new(0),
      widest: .new(0),
      columns: 0,
    ),
  );

  List<int> get before => _packed.before;

  List<int> get after => _packed.after;

  Iterable<String> get widest =>
      _packed.widest.map((index) => this[index].text);

  int get columns => _packed.columns;

  @override
  int get length => _packed.ends.length;

  @override
  set length(int length) => throw UnsupportedError('Diff lines stay as read.');

  DiffKind kindAt(int index) => switch ((before[index], after[index])) {
    (0, 0) => .hunk,
    (0, _) => .added,
    (_, 0) => .removed,
    _ => .context,
  };

  bool changedAt(int index) => (before[index] == 0) != (after[index] == 0);

  @override
  DiffLine operator [](int index) {
    int? number(int stored) => stored == 0 ? null : stored;
    final ends = _packed.ends;
    return DiffLine(
      kindAt(index),
      _packed.text.substring(index == 0 ? 0 : ends[index - 1], ends[index]),
      index: index,
      oldNumber: number(before[index]),
      newNumber: number(after[index]),
    );
  }

  @override
  void operator []=(int index, DiffLine line) => length = 0;
}

const shownChars = 1000;

({String text, bool cut}) shownText(String text) {
  if (text.length <= shownChars) return (text: text, cut: false);
  final end = text.codeUnitAt(shownChars - 1) & 0xFC00 == 0xD800
      ? shownChars - 1
      : shownChars;
  return (text: text.substring(0, end), cut: true);
}

typedef SplitRow = ({int? left, int? right});

List<SplitRow> splitRows(DiffLines lines) {
  final rows = <SplitRow>[];
  var (removed, added, at) = (0, 0, 0);
  void pair() {
    final (left, right) = (at - added - removed, at - added);
    for (var row = 0; row < math.max(removed, added); row++) {
      rows.add((
        left: row < removed ? left + row : null,
        right: row < added ? right + row : null,
      ));
    }
    removed = added = 0;
  }

  for (; at < lines.length; at++) {
    switch (lines.kindAt(at)) {
      case .removed:
        if (added > 0) pair();
        removed++;
      case .added:
        added++;
      case .hunk || .context:
        pair();
        rows.add((left: at, right: at));
    }
  }
  pair();
  return rows;
}
