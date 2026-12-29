import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'linked_items_test.dart' show linkOf;

void main() {
  testWidgets('a click on the pull request in the thread details opens it in '
      'the right panel', (tester) async {
    var opened = 0;
    await pumpCard(
      tester,
      session: FakeSession()
        ..gitBackend = FakeGit(
          status: gitStatusOf(
            pullRequest: const BranchPullRequest(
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

  testWidgets('a pull request the agent watches says so in the thread details '
      'and stops there', (tester) async {
    final link = linkOf(7, watching: true);
    final state = await pumpCard(
      tester,
      session: FakeSession()
        ..gitBackend = FakeGit(
          status: gitStatusOf(
            pullRequest: BranchPullRequest(
              number: 7,
              title: 'Add a feature',
              url: link.pullRequest.url,
              state: 'open',
              draft: false,
              base: 'main',
            ),
          ),
        ),
      links: [link],
    );
    await tap(tester, find.bySemanticsLabel('Stop watching #7'));
    final host = state.hostOf(null)! as FakeAgentHost;
    expect(host.calls, contains('unwatch thread-1 github.com/acme/api#7'));
  });
}
