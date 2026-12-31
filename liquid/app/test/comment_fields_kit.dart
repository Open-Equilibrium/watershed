import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/issue_detail.dart';
import 'package:liquid/src/agent/pull_request_composer.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_request_thread.dart';
import 'package:liquid/src/diff/review_comment_views.dart';
import 'package:liquid/src/session/session_state.dart';

import 'comments_kit.dart';
import 'fake_backend.dart' hide threadOf;
import 'focus_kit.dart';
import 'messages_issues_test.dart' show detailOf;
import 'pull_request_detail_test.dart' show threadOf;

typedef CommentCase = ({
  Finder field,
  Iterable<String> Function() sent,
  String Function(String text) said,
  String Function()? refused,
});

Finder _key(String key) => find.byKey(Key(key));

String Function() _refusal(FakeGit git, String call) => () {
  git.failures[call] = StateError('offline');
  return 'Looks good';
};

const _place = (environment: null, url: 'https://github.com/o/r/pull/7');

Future<FakeGit> _pump(
  WidgetTester tester,
  Widget Function(SessionState state, FakeGit git) build,
) async {
  final git = FakeGit();
  final state = SessionState(FakeAgentHost(git: git));
  addTearDown(state.dispose);
  await pumpApp(
    tester,
    Scaffold(body: SingleChildScrollView(child: build(state, git))),
  );
  return git;
}

Future<FakeGit> _thread(WidgetTester tester) => _pump(
  tester,
  (state, git) => PullRequestThreadView(
    state: state,
    git: git,
    number: 7,
    place: _place,
    thread: threadOf('t1', path: 'src/a.rs', line: 2, canEdit: true),
    detail: pullRequestDetailOf(editComment: true),
    onChanged: () {},
  ),
);

Future<FakeGit> _issue(WidgetTester tester) => _pump(
  tester,
  (state, git) => SizedBox(
    height: 560,
    child: IssueDetailView(
      state: state,
      git: git,
      environment: null,
      detail: detailOf(),
      reads: 0,
      onChanged: () {},
    ),
  ),
);

final commentFields = <String, Future<CommentCase> Function(WidgetTester)>{
  'comment on a Page': (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, 't1');
    await openComments(tester);
    return (
      field: inside(_key('write comment'), find.byType(TextField)),
      sent: () => kit.commentsOn(kit.pageOf('t1')).map((made) => made.text),
      said: (String text) => text,
      refused: () => 'word ' * 2001,
    );
  },
  'comment on a line': (tester) async {
    final sent = <String>[];
    await _pump(
      tester,
      (_, _) => ReviewCommentBox(
        rangeLabel: '1',
        onCancel: () {},
        onComment: sent.add,
      ),
    );
    return (
      field: _key('diff-comment-field'),
      sent: () => sent,
      said: (String text) => text,
      refused: null,
    );
  },
  'comment on a pull request': (tester) async {
    final (text, focus) = (TextEditingController(), FocusNode());
    addTearDown(text.dispose);
    addTearDown(focus.dispose);
    final git = await _pump(
      tester,
      (state, git) => PullRequestComposer(
        state: state,
        git: git,
        number: 7,
        place: _place,
        text: text,
        focus: focus,
        detail: pullRequestDetailOf(),
        head: null,
        files: const [],
        onSent: () {},
        refresh: () async {},
      ),
    );
    return (
      field: _key('pull request composer'),
      sent: () => git.calls,
      said: (String text) => 'pr 7 comment $text',
      refused: _refusal(git, 'commentOnPullRequest'),
    );
  },
  'reply in a pull request': (tester) async {
    final git = await _thread(tester);
    return (
      field: _key('thread reply t1'),
      sent: () => git.calls,
      said: (String text) => 'pr 7 thread t1 reply $text',
      refused: _refusal(git, 'replyToPullRequestThread'),
    );
  },
  'edited comment of a pull request': (tester) async {
    final git = await _thread(tester);
    await tap(tester, find.byTooltip('Edit comment'));
    return (
      field: _key('edit t1-1'),
      sent: () => git.calls,
      said: (String text) => 'pr 7 comment t1-1 edit $text',
      refused: _refusal(git, 'updatePullRequestComment'),
    );
  },
  'comment on an issue': (tester) async {
    final git = await _issue(tester);
    await tester.scrollUntilVisible(
      find.text('Comment'),
      200,
      scrollable: find.byType(Scrollable).at(1),
    );
    return (
      field: _key('issue comment'),
      sent: () => git.calls,
      said: (String text) => 'issue 7 comment $text',
      refused: _refusal(git, 'commentOnIssue'),
    );
  },
};

Future<void> _pullRequest(WidgetTester tester) => _pump(
  tester,
  (state, git) => SizedBox(
    height: 560,
    child: PullRequestView(
      state: state,
      git: git,
      environment: null,
      project: null,
      onRefresh: () async {},
      pr: pullRequestOf(),
      detail: pullRequestDetailOf(can: abilitiesOf(edit: true)),
    ),
  ),
);

final editedFields = <String, Future<Finder> Function(WidgetTester)>{
  'title of a pull request': (tester) async {
    await _pullRequest(tester);
    await tap(tester, find.byTooltip('Edit title'));
    return _key('Pull request title');
  },
  'description of a pull request': (tester) async {
    await _pullRequest(tester);
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('Edit description'));
    return _key('Pull request description');
  },
  'title of an issue': (tester) async {
    await _issue(tester);
    await tap(tester, find.byTooltip('Edit title'));
    return _key('Issue title');
  },
  'description of an issue': (tester) async {
    await _issue(tester);
    await tap(tester, find.text('Edit description'));
    return _key('Issue description');
  },
};
