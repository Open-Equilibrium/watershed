import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/issues_page.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeIssueSummary issueOf({
  required int number,
  required String title,
  String state = 'open',
}) => BridgeIssueSummary(
  reference: BridgeIssueRef(
    tracker: 'github',
    host: 'github.com',
    scope: 'owner/repo',
    key: '$number',
  ),
  displayKey: '#$number',
  title: title,
  url: 'https://github.com/owner/repo/issues/$number',
  state: state,
  stateName: state == 'open' ? 'Open' : 'Closed',
  author: 'octo',
  updated: '2026-11-16T10:00:00.000Z',
  labels: const ['bug'],
  assignees: const ['ana'],
  comments: 3,
);

void main() {
  Future<FakeGit> pumpPage(
    WidgetTester tester, {
    BridgeIssueListing listing = const BridgeIssueListing(
      issues: [],
      problems: [],
    ),
  }) async {
    final git = FakeGit()..issueListing = listing;
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: IssuesPage(state: state, onClose: () {}),
      ),
    );
    return git;
  }

  testWidgets(
    'the Issues page lists the project’s open issues, filters them by state '
    'and involvement, and opens one in its detail',
    (tester) async {
      final git = await pumpPage(
        tester,
        listing: BridgeIssueListing(
          issues: [
            issueOf(number: 7, title: 'Crash on start'),
            issueOf(number: 9, title: 'Old bug', state: 'closed'),
          ],
          problems: const [],
        ),
      );
      expect(git.calls, ['issues open all']);
      expectOne(find.text('Crash on start'));
      await tap(tester, find.text('Closed'));
      expect(git.calls.last, 'issues closed all');
      await tap(tester, find.text('Assigned'));
      expect(git.calls.last, 'issues closed assigned');
      git.issueDetail = BridgeIssueDetail(
        summary: issueOf(number: 7, title: 'Crash on start'),
        body: 'It crashes when the app starts.',
      );
      await tap(tester, find.text('Crash on start'));
      expect(git.calls.last, 'issue 7');
      expectOne(find.text('It crashes when the app starts.'));
      await tap(tester, find.byTooltip('Back to the list'));
      expectOne(find.text('Old bug'));
    },
  );

  testWidgets(
    'a search narrows the list by the words typed, a project without issues '
    'says so, and a tracker that cannot be read says why',
    (tester) async {
      final git = await pumpPage(
        tester,
        listing: const BridgeIssueListing(issues: [], problems: ['No token.']),
      );
      expectOne(find.text('No issues yet.'));
      expectOne(find.text('No token.'));
      await tester.enterText(find.byKey(const Key('issues search')), 'crash');
      await tester.pumpAndSettle();
      expect(git.calls.last, 'issues open all crash');
      expectOne(find.text('No results'));
    },
  );
}
