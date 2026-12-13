import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/git_state.dart';
import 'package:liquid/src/session/review_drafts.dart';

PendingLineComment pendingOf(String body, {String diff = '+new'}) => (
  path: 'src/a.rs',
  shown: BridgeReviewComment(
    sectionId: 'pull-request:7',
    sectionTitle: '#7',
    filePath: 'src/a.rs',
    startIndex: 1,
    endIndex: 2,
    rangeLabel: 'L1-L2',
    text: body,
    diff: diff,
    fenceLanguage: 'rust',
  ),
  sent: BridgeLineComment(
    key: 'src/a.rs',
    position: const BridgeReviewPosition(
      side: BridgeLineSide.added,
      newLine: 2,
    ),
    start: const BridgeReviewPosition(
      side: BridgeLineSide.context,
      oldLine: 1,
      newLine: 1,
    ),
    body: body,
  ),
);

void main() {
  test('pending line comments are saved and come back after a restart', () {
    final saved = <Map<String, Object?>>[];
    final drafts = ReviewDrafts()..saveTo = (json) async => saved.add(json);
    drafts.set('https://github.com/o/r/pull/7', [pendingOf('Rename it')]);

    final restored = ReviewDrafts()
      ..restore(jsonDecode(jsonEncode(saved.last)) as Map<String, Object?>);
    expect(restored.value, drafts.value);

    drafts.set('https://github.com/o/r/pull/7', const []);
    expect(saved.last, {'pullRequests': <Object?>[]});
  });

  test(
    'the oldest pull requests are dropped when the drafts would not fit',
    () {
      final saved = <Map<String, Object?>>[];
      final drafts = ReviewDrafts()..saveTo = (json) async => saved.add(json);
      final big = 'x' * 20000;
      for (final number in [1, 2, 3, 4]) {
        drafts.set('https://github.com/o/r/pull/$number', [
          pendingOf('#$number', diff: big),
        ]);
      }
      expect(utf8.encode(jsonEncode(saved.last)).length, lessThan(64 * 1024));
      final kept = ReviewDrafts()..restore(saved.last);
      expect(kept.value.keys, [
        'https://github.com/o/r/pull/2',
        'https://github.com/o/r/pull/3',
        'https://github.com/o/r/pull/4',
      ]);
    },
  );
}
