import 'dart:math' as math;

import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/turn_scope.dart';
import 'diff_model.dart';

typedef ReviewSection = ({String id, String title});

typedef ReviewRange = ({int start, int end});

class ReviewDraft(
  final String section,
  final String path,
  DiffLines lines,
  int anchor,
  int end,
) {
  this
    : _backwards = anchor > end,
      _selected = lines.sublist(
        math.min(anchor, end),
        math.max(anchor, end) + 1,
      );
  final bool _backwards;
  final List<DiffLine> _selected;
  DiffLines? _placed;
  ReviewRange? _range;

  int? anchorOn(DiffLines lines) {
    final range = rangeOn(lines);
    return _backwards ? range?.end : range?.start;
  }

  ReviewRange? rangeOn(DiffLines lines) {
    if (!identical(_placed, lines)) {
      _placed = lines;
      _range = _locate(lines);
    }
    return _range;
  }

  ReviewRange? _locate(DiffLines lines) {
    final first = _selected.first;
    final start = first.newNumber == null
        ? lines.before.indexOf(first.oldNumber!)
        : lines.after.indexOf(first.newNumber!);
    if (start < 0 || start + _selected.length > lines.length) return null;
    for (final (offset, was) in _selected.indexed) {
      final now = lines[start + offset];
      if (now.oldNumber != was.oldNumber ||
          now.newNumber != was.newNumber ||
          now.text != was.text) {
        return null;
      }
    }
    return (start: start, end: start + _selected.length - 1);
  }
}

ReviewSection fileSection(String path) =>
    (id: 'file:$path', title: 'File comment');

ReviewSection pullRequestSection(int number) =>
    (id: 'pull-request:$number', title: '#$number');

ReviewSection diffSection(
  DiffScope scope, {
  int? turn,
  Repository? repository,
}) {
  final (id, title) = switch (scope) {
    OneTurn() || LatestTurn() when turn != null => ('turn:$turn', 'Turn $turn'),
    AllTurns() => ('all-turns', 'All turns'),
    UncommittedChanges() => ('uncommitted', 'Uncommitted changes'),
    BranchChanges() => ('branch', 'Branch changes'),
    OneCommit(:final sha, :final subject) => ('commit:$sha', subject),
    _ => ('diff', 'Diff'),
  };
  return repository == null
      ? (id: id, title: title)
      : (
          id: '$id@${repository.repositoryPath}',
          title: '$title in ${repository.name}',
        );
}

bool savedCommentAt(BridgeReviewComment comment, DiffLines lines, int end) {
  final start = end - (comment.endIndex - comment.startIndex);
  if (start < 0 ||
      start > end ||
      !comment.rangeLabel.endsWith('${lineNumberOf(lines[end])}')) {
    return false;
  }
  final found = reviewCommentOf(
    section: (id: comment.sectionId, title: comment.sectionTitle),
    filePath: comment.filePath,
    lines: lines,
    start: start,
    end: end,
    text: '',
  );
  return found.rangeLabel == comment.rangeLabel && found.diff == comment.diff;
}

BridgeReviewComment reviewCommentOf({
  required ReviewSection section,
  required String filePath,
  required List<DiffLine> lines,
  required int start,
  required int end,
  required String text,
}) {
  final selected = lines.sublist(start, end + 1);
  final first = selected.first.newNumber ?? selected.first.oldNumber;
  final last = selected.last.newNumber ?? selected.last.oldNumber;
  final marker = _markerOf(selected);
  final range = first == null || last == null
      ? (selected.length == 1 ? 'line' : '${selected.length} lines')
      : first == last
      ? '$marker$first'
      : '$marker$first to $marker$last';
  return BridgeReviewComment(
    sectionId: section.id,
    sectionTitle: section.title,
    filePath: filePath,
    startIndex: start,
    endIndex: end,
    rangeLabel: range,
    text: text.trim(),
    diff: selected
        .map((line) => '${_signOf(line.kind)}${line.text}')
        .join('\n'),
    fenceLanguage: 'diff',
  );
}

String reviewCommentLabel(BridgeReviewComment comment) {
  final path = comment.filePath;
  final name = path.substring(path.lastIndexOf('/') + 1);
  final number = RegExp(r'^pull-request:(\d+)$')
      .firstMatch(comment.sectionId)?[1];
  if (number == null) return '$name ${comment.rangeLabel}';
  if (path == 'PR #$number') return '#$number';
  return '#$number $name ${comment.rangeLabel}';
}

int? lineNumberOf(DiffLine line) => line.newNumber ?? line.oldNumber;

String _markerOf(List<DiffLine> selected) {
  final kind = selected.first.kind;
  if (kind != .added && kind != .removed) return '';
  return selected.every((line) => line.kind == kind) ? _signOf(kind) : '';
}

String _signOf(DiffKind kind) => switch (kind) {
  .added => '+',
  .removed => '-',
  .context || .hunk => ' ',
};
