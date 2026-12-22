import 'dart:math' as math;

import '../rust/api/details.dart';
import '../rust/api/session.dart';
import '../session/turn_scope.dart';
import 'diff_model.dart';

typedef ReviewSection = ({String id, String title});

typedef ReviewDraft = ({String section, String path, int anchor, int end});

ReviewSection fileSection(String path) =>
    (id: 'file:$path', title: 'File comment');

ReviewSection pullRequestSection(int number) =>
    (id: 'pull-request:$number', title: '#$number');

ReviewSection diffSection(
  DiffScope scope, {
  int? turn,
  BridgeRepository? repository,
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

({int start, int end}) draftRange(ReviewDraft draft) => (
  start: math.min(draft.anchor, draft.end),
  end: math.max(draft.anchor, draft.end),
);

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
  if (kind != DiffKind.added && kind != DiffKind.removed) return '';
  return selected.every((line) => line.kind == kind) ? _signOf(kind) : '';
}

String _signOf(DiffKind kind) => switch (kind) {
  DiffKind.added => '+',
  DiffKind.removed => '-',
  DiffKind.context || DiffKind.hunk => ' ',
};
