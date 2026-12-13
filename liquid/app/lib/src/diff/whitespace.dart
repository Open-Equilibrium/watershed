import 'diff_model.dart';

const _pairLimit = 1 << 20;
final _space = RegExp(r'\s+');

List<DiffLine> ignoringWhitespace(List<DiffLine> lines) {
  final shown = <DiffLine>[];
  var index = 0;
  while (index < lines.length) {
    final line = lines[index];
    if (line.kind != DiffKind.removed && line.kind != DiffKind.added) {
      shown.add(line);
      index++;
      continue;
    }
    final removed = <DiffLine>[];
    final added = <DiffLine>[];
    while (index < lines.length &&
        (lines[index].kind == DiffKind.removed ||
            lines[index].kind == DiffKind.added)) {
      (lines[index].kind == DiffKind.removed ? removed : added).add(
        lines[index],
      );
      index++;
    }
    shown.addAll(_matched(removed, added));
  }
  return shown;
}

List<DiffLine> _matched(List<DiffLine> removed, List<DiffLine> added) {
  if (removed.isEmpty ||
      added.isEmpty ||
      removed.length * added.length > _pairLimit) {
    return [...removed, ...added];
  }
  String bare(DiffLine line) => line.text.replaceAll(_space, '');
  final before = removed.map(bare).toList();
  final after = added.map(bare).toList();
  final width = after.length + 1;
  final common = List.filled((before.length + 1) * width, 0);
  for (var i = before.length - 1; i >= 0; i--) {
    for (var j = after.length - 1; j >= 0; j--) {
      common[i * width + j] = before[i] == after[j]
          ? common[(i + 1) * width + j + 1] + 1
          : _max(common[(i + 1) * width + j], common[i * width + j + 1]);
    }
  }
  final gone = <DiffLine>[];
  final come = <DiffLine>[];
  final shown = <DiffLine>[];
  void flush() {
    shown
      ..addAll(gone)
      ..addAll(come);
    gone.clear();
    come.clear();
  }

  var i = 0;
  var j = 0;
  while (i < before.length && j < after.length) {
    if (before[i] == after[j]) {
      flush();
      shown.add(
        DiffLine(
          DiffKind.context,
          added[j].text,
          oldNumber: removed[i].oldNumber,
          newNumber: added[j].newNumber,
        ),
      );
      i++;
      j++;
    } else if (common[(i + 1) * width + j] >= common[i * width + j + 1]) {
      gone.add(removed[i++]);
    } else {
      come.add(added[j++]);
    }
  }
  gone.addAll(removed.skip(i));
  come.addAll(added.skip(j));
  flush();
  return shown;
}

int _max(int a, int b) => a > b ? a : b;
