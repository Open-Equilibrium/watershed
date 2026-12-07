import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/git.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('a click on the pull request in the thread details opens it in '
      'the right panel', (tester) async {
    var opened = 0;
    await pumpCard(
      tester,
      session: FakeSession()
        ..gitBackend = FakeGit(
          status: gitStatusOf(
            pullRequest: const BridgeBranchPullRequest(
              number: 7,
              title: 'Add a feature',
              url: 'https://github.com/o/r/pull/7',
              state: 'open',
              draft: false,
              base: 'main',
            ),
          ),
        ),
      onPullRequest: () {
        opened++;
      },
    );
    await tap(tester, find.text('#7: Add a feature'));
    expect(opened, 1);
  });
}
