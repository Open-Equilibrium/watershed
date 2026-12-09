import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const _pr = BridgeBranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'open',
  draft: false,
  base: 'main',
);

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  Future<FakeGit> pump(
    WidgetTester tester, {
    List<BridgePullRequestFile> files = const [],
    List<BridgeTimelineEvent> timeline = const [],
    String? action,
  }) async {
    final git = FakeGit()
      ..changedFiles = [...files]
      ..timeline = [...timeline];
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: PullRequestView(
          state: state,
          pr: _pr,
          detail: pullRequestDetailOf(action: action),
        ),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
    return git;
  }

  testWidgets(
    'the Code tab lists each changed file with its line counts, and a file '
    'opens its lines',
    (tester) async {
      await pump(
        tester,
        files: const [
          BridgePullRequestFile(
            key: 'src/a.rs',
            path: 'src/a.rs',
            added: 2,
            removed: 1,
            patch:
                'diff --git a/src/a.rs b/src/a.rs\n'
                '--- a/src/a.rs\n'
                '+++ b/src/a.rs\n'
                '@@ -1,2 +1,3 @@\n'
                '-old\n'
                '+new\n'
                '+more\n'
                ' keep\n',
          ),
          BridgePullRequestFile(
            key: 'README.md',
            path: 'README.md',
            added: 1,
            removed: 0,
            patch: '',
          ),
        ],
      );
      expectOne(find.text('src/a.rs'));
      expectOne(find.text('README.md'));
      expectOne(find.text('+2'));
      expectOne(find.text('−1'));
      expectNone(find.text('new'));
      await tap(tester, find.text('src/a.rs'));
      expectOne(find.text('new'));
      expectOne(find.text('old'));
    },
  );

  testWidgets('the Timeline tab lists commits, comments and reviews in order', (
    tester,
  ) async {
    await pump(
      tester,
      timeline: const [
        BridgeTimelineEvent(
          at: '2026-11-30T08:00:00.000Z',
          kind: 'commit',
          author: 'bo',
          text: 'Fix tests',
          state: null,
        ),
        BridgeTimelineEvent(
          at: '2026-12-01T10:00:00.000Z',
          kind: 'comment',
          author: 'ann',
          text: 'Looks good',
          state: null,
        ),
      ],
    );
    await tap(tester, find.text('Timeline'));
    expectOne(find.text('Fix tests'));
    expectOne(find.text('Looks good'));
    expect(
      tester.getTopLeft(find.text('Fix tests')).dy,
      lessThan(tester.getTopLeft(find.text('Looks good')).dy),
    );
  });

  testWidgets(
    'a comment goes to the backend as a comment, and a review goes with its '
    'verdict',
    (tester) async {
      final git = await pump(tester);
      await tap(tester, find.text('Timeline'));
      await tester.enterText(find.byType(TextField), 'Looks good');
      await tap(tester, find.text('Send'));
      expect(git.calls, contains('pr 7 comment Looks good'));

      await tap(tester, find.text('Approve'));
      await tester.enterText(find.byType(TextField), 'Ship it');
      await tap(tester, find.text('Send'));
      expect(git.calls, contains('pr 7 review approve Ship it'));
    },
  );

  testWidgets('Merge asks first, then merges with the method T3 offers', (
    tester,
  ) async {
    final git = await pump(tester, action: 'merge');
    await tap(tester, find.text('Merge'));
    expectOne(find.text('Merge pull request?'));
    expect(git.calls, isEmpty);
    await tap(
      tester,
      find.descendant(
        of: find.byType(ActionDialog),
        matching: find.text('Merge'),
      ),
    );
    expect(git.calls, contains('pr 7 merge merge=squash'));
  });
}
