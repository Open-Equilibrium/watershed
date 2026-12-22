import 'dart:async';
import 'dart:isolate';
import 'dart:math' as math;

import '../rust/api/events.dart';

class const FileRow({
  required final String name,
  required final int depth,
  required final String folder,
  final BridgeFileChange? change,
});

List<FileRow> fileTree(List<BridgeFileChange> changes) {
  final root = _Folder('');
  for (final change in changes) {
    final parts = change.shown.split('/');
    var folder = root;
    for (final part in parts.take(parts.length - 1)) {
      folder = folder.folders.putIfAbsent(
        part,
        () => _Folder(folder.path.isEmpty ? part : '${folder.path}/$part'),
      );
    }
    folder.files[parts.last] = change;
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
          change: folder.files[name],
        ),
      );
    }
  }

  visit(root, 0);
  return rows;
}

class _Folder(final String path) {
  final folders = <String, _Folder>{};
  final files = <String, BridgeFileChange>{};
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
  final int? oldNumber,
  final int? newNumber,
});

const shownChars = 1000;

({String text, bool cut}) shownText(String text) {
  if (text.length <= shownChars) return (text: text, cut: false);
  final end = text.codeUnitAt(shownChars - 1) & 0xFC00 == 0xD800
      ? shownChars - 1
      : shownChars;
  return (text: text.substring(0, end), cut: true);
}

int columnsOf(String text) {
  var sum = 0;
  for (var index = 0; index < text.length; index++) {
    sum += text.codeUnitAt(index) < 0x80 ? 1 : 2;
  }
  return sum;
}

({List<String> texts, int columns}) widestLines(
  List<DiffLine> lines, {
  int count = 8,
}) {
  String shownLine(String raw) {
    final shown = shownText(raw);
    return shown.cut ? '${shown.text}…' : shown.text;
  }

  List<String> longest(int Function(String text) measure) {
    final widest = <({String text, int columns})>[];
    for (final line in lines) {
      final text = shownLine(line.text);
      final width = measure(text);
      if (widest.length == count && width <= widest.last.columns) continue;
      final at = widest.indexWhere((wide) => wide.columns < width);
      widest.insert(at < 0 ? widest.length : at, (text: text, columns: width));
      if (widest.length > count) widest.removeLast();
    }
    return [for (final wide in widest) wide.text];
  }

  var columns = 0;
  for (final line in lines) {
    columns = math.max(columns, columnsOf(shownLine(line.text)));
  }
  return (
    texts: {...longest((text) => text.length), ...longest(columnsOf)}.toList(),
    columns: columns,
  );
}

final _hunk = RegExp(r'^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@');

List<DiffLine> parsePatch(String patch) {
  final lines = <DiffLine>[];
  var oldNumber = 0;
  var newNumber = 0;
  var inHunk = false;
  for (final line in patch.split('\n')) {
    if (line.startsWith('diff --git ')) {
      inHunk = false;
      continue;
    }
    final hunk = _hunk.firstMatch(line);
    if (hunk != null) {
      inHunk = true;
      oldNumber = int.parse(hunk.group(1)!);
      newNumber = int.parse(hunk.group(2)!);
      lines.add(DiffLine(.hunk, line));
    } else if (!inHunk || line.isEmpty || line.startsWith(r'\')) {
      continue;
    } else if (line.startsWith('+')) {
      lines.add(DiffLine(.added, line.substring(1), newNumber: newNumber++));
    } else if (line.startsWith('-')) {
      lines.add(DiffLine(.removed, line.substring(1), oldNumber: oldNumber++));
    } else {
      lines.add(
        DiffLine(
          .context,
          line.substring(1),
          oldNumber: oldNumber++,
          newNumber: newNumber++,
        ),
      );
    }
  }
  return lines;
}

typedef PatchParser = FutureOr<List<DiffLine>> Function(String patch);

Future<List<DiffLine>> parsePatchInBackground(String patch) =>
    Isolate.run(() => parsePatch(patch));

class const SplitRow({
  final DiffLine? hunk,
  final DiffLine? left,
  final DiffLine? right,
});

List<SplitRow> splitRows(List<DiffLine> lines) {
  final rows = <SplitRow>[];
  final removed = <DiffLine>[];
  final added = <DiffLine>[];
  void pair() {
    for (
      var index = 0;
      index < math.max(removed.length, added.length);
      index++
    ) {
      rows.add(
        SplitRow(
          left: index < removed.length ? removed[index] : null,
          right: index < added.length ? added[index] : null,
        ),
      );
    }
    removed.clear();
    added.clear();
  }

  for (final line in lines) {
    switch (line.kind) {
      case .removed:
        if (added.isNotEmpty) pair();
        removed.add(line);
      case .added:
        added.add(line);
      case .hunk:
        pair();
        rows.add(SplitRow(hunk: line));
      case .context:
        pair();
        rows.add(SplitRow(left: line, right: line));
    }
  }
  pair();
  return rows;
}
