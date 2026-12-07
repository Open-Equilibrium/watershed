import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/diff/review_comments.dart';

void main() {
  test('a comment on added lines is T3 Code\'s review comment for them', () {
    final lines = [
      const DiffLine(DiffKind.hunk, '@@ -1,2 +1,4 @@'),
      const DiffLine(DiffKind.context, 'a', oldNumber: 1, newNumber: 1),
      const DiffLine(DiffKind.added, 'b', newNumber: 2),
      const DiffLine(DiffKind.added, 'c', newNumber: 3),
      const DiffLine(DiffKind.context, 'd', oldNumber: 2, newNumber: 4),
    ];
    final comment = reviewCommentOf(
      sectionId: 'turn:2',
      sectionTitle: 'Turn 2',
      filePath: 'lib/app.dart',
      lines: lines,
      start: 2,
      end: 3,
      text: ' Rename this. ',
    );
    expect(comment.sectionId, 'turn:2');
    expect(comment.sectionTitle, 'Turn 2');
    expect(comment.filePath, 'lib/app.dart');
    expect(comment.startIndex.toInt(), 2);
    expect(comment.endIndex.toInt(), 3);
    expect(comment.rangeLabel, '+2 to +3');
    expect(comment.diff, '+b\n+c');
    expect(comment.text, 'Rename this.');
    expect(comment.fenceLanguage, 'diff');
  });
}
