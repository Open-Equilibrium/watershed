import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_review.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const _pr = BranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'open',
  draft: false,
  base: 'main',
);

TimelineEvent eventOf(
  String kind,
  String author,
  String at, {
  String text = '',
  String? state,
  String? id,
  List<Reaction> reactions = const [],
}) => TimelineEvent(
  at: '2026-12-${at}T10:00:00.000Z',
  kind: kind,
  author: author,
  text: text,
  state: state,
  id: id,
  reactions: reactions,
);

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late SessionState shown;
  late void Function(BridgePullRequestDetail? detail) give;
  Completer<void>? refreshing;

  Future<FakeGit> pump(
    WidgetTester tester,
    BridgePullRequestDetail detail, {
    List<TimelineEvent> timeline = const [],
    PullRequestStack? stack,
    bool onPage = false,
    void Function(FakeGit git)? before,
  }) async {
    final git = FakeGit()
      ..detail = detail
      ..timeline = [...timeline]
      ..stack = stack;
    before?.call(git);
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    shown = state;
    BridgePullRequestDetail? read = detail;
    refreshing = null;
    await pumpApp(
      tester,
      Scaffold(
        body: StatefulBuilder(
          builder: (context, set) {
            give = (detail) => set(() => read = detail);
            return PullRequestView(
              state: state,
              git: git,
              environment: fakeEnvironment,
              project: onPage
                  ? (
                      address: null,
                      environment: fakeEnvironment,
                      root: acmeRoot,
                    )
                  : null,
              onRefresh: () async {
                await refreshing?.future;
                give(git.detail);
              },
              pr: _pr,
              detail: read,
            );
          },
        ),
      ),
      size: const Size(900, 900),
    );
    await tester.pumpAndSettle();
    return git;
  }

  Future<void> openMore(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('pull request menu')));

  testWidgets('the title is edited in place, and a title the host refuses '
      'stays in its editor', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(can: abilitiesOf(edit: true)),
    );
    final field = find.byKey(const Key('Pull request title'));
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(field, '   ');
    await tap(tester, find.text('Save'));
    expect(git.calls, isEmpty);
    await tap(tester, find.byTooltip('Edit title'));
    await tester.enterText(field, 'Add a better feature');
    git
      ..failures['updatePullRequest'] = StateError('no')
      ..detail = pullRequestDetailOf(
        title: 'Add a better feature',
        can: abilitiesOf(edit: true),
      );
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(shown.notice.value?.text, contains('The title could not be saved'));
    expectOne(field);
    git.failures.clear();
    await tap(tester, find.text('Save'));
    expect(git.calls, ['pr 7 edit title=Add a better feature']);
    expectNone(field);
    expectOne(find.text('Add a better feature'));
    await tap(tester, find.byTooltip('Edit title'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(field);
  });

  testWidgets('the description can be edited down to nothing, and neither is '
      'offered to a viewer who may not edit', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(body: 'Why', can: abilitiesOf(edit: true)),
    );
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('Edit description'));
    await tester.enterText(
      find.byKey(const Key('Pull request description')),
      '',
    );
    await tap(tester, find.text('Save'));
    expect(git.calls, ['pr 7 edit body=']);

    await tester.pumpWidget(const SizedBox.shrink());
    await pump(tester, pullRequestDetailOf(body: 'Why'));
    await tap(tester, find.text('Summary'));
    expectNone(find.text('Edit description'));
    expectNone(find.byTooltip('Edit title'));
  });

  testWidgets('an unsaved description stays through another tab, a save that '
      'fails there and a pull request that is read again', (tester) async {
    final detail = pullRequestDetailOf(
      body: 'Why',
      can: abilitiesOf(edit: true),
    );
    final git = await pump(tester, detail);
    final field = find.byKey(const Key('Pull request description'));
    String typed() => tester.widget<TextField>(field).controller!.text;
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('Edit description'));
    await tester.enterText(field, 'Because');
    await tap(tester, find.text('Timeline'));
    expectNone(field);
    await tap(tester, find.text('Summary'));
    expect(typed(), 'Because');

    give(null);
    await tester.pumpAndSettle();
    expectNone(field);
    give(detail);
    await tester.pumpAndSettle();
    expect(typed(), 'Because');

    final sending = git.gates['updatePullRequest'] = Completer<void>();
    git.failures['updatePullRequest'] = StateError('no');
    await tap(tester, find.text('Save'));
    await tap(tester, find.text('Timeline'));
    sending.complete();
    await tester.pumpAndSettle();
    expect(shown.notice.value?.text, contains('Could not save the'));
    await tap(tester, find.text('Summary'));
    expect(typed(), 'Because');
  });

  testWidgets('a second edit waits until the first is read back, and starts '
      'from it even when the old text is read again', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(body: 'Why', can: abilitiesOf(edit: true)),
    );
    final field = find.byKey(const Key('Pull request description'));
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('Edit description'));
    await tester.enterText(field, 'Because');
    final reading = refreshing = Completer<void>();
    await tap(tester, find.text('Save'));
    expect(git.calls, ['pr 7 edit body=Because']);
    expectOne(find.text('Saving...'));
    expectNone(find.text('Edit description'));
    reading.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit description'));
    expect(tester.widget<TextField>(field).controller!.text, 'Because');
  });

  testWidgets('reviewers and labels are picked together and sent once their '
      'picker closes, removals first for people', (tester) async {
    BridgeReviewerCandidate person(String id, {bool asked = false}) =>
        BridgeReviewerCandidate(
          reviewer: BridgeReviewer(
            id: id,
            kind: id == 'core' ? 'team' : 'user',
          ),
          login: id,
          requested: asked,
        );
    BridgeLabelCandidate label(String name, {bool applied = false}) =>
        BridgeLabelCandidate(name: name, shown: name, applied: applied);
    final git = await pump(
      tester,
      pullRequestDetailOf(
        reviewers: const ['ann'],
        labels: const [PullRequestLabel(name: 'bug', color: 'd73a4a')],
        reviewDecision: 'review-required',
        can: abilitiesOf(requestReviewers: true, label: true),
      ),
      timeline: [
        eventOf('review', 'zoe', '01', state: 'APPROVED'),
        eventOf('commit', 'bo', '02'),
      ],
      before: (git) => git
        ..reviewerChoices = BridgeReviewerCandidates(
          candidates: [
            person('ann', asked: true),
            person('bo'),
            person('core'),
          ],
          truncated: true,
        )
        ..labelChoices = BridgeLabelCandidates(
          candidates: [label('bug', applied: true), label('docs')],
          truncated: false,
        ),
    );
    await tap(tester, find.text('Summary'));
    expectOne(find.text('ann'));
    expectOne(find.byTooltip('zoe approved before the latest commit'));
    expectOne(find.text('Review required'));
    expectOne(find.text('bug'));

    await tap(tester, find.byTooltip('Request a review'));
    expectOne(
      find.text(
        'This repository has more people with access than are listed here. '
        'Ask for the rest on the host.',
      ),
    );
    await tap(tester, find.text('ann').last);
    await tap(tester, find.text('bo'));
    await tap(tester, find.text('core'));
    expect(git.calls, isEmpty);
    await tester.tapAt(const Offset(5, 895));
    await tester.pumpAndSettle();
    expect(git.calls, [
      'pr 7 take back user:ann',
      'pr 7 ask user:bo team:core',
    ]);

    git.calls.clear();
    await tap(tester, find.byTooltip('Change labels'));
    await tester.enterText(find.byKey(const Key('candidate search')), 'doc');
    await tester.pumpAndSettle();
    await tap(tester, find.text('docs'));
    await tester.enterText(find.byKey(const Key('candidate search')), 'x');
    await tester.pumpAndSettle();
    expectOne(find.text('No label matches that.'));
    git.failures['setPullRequestLabels'] = StateError('no');
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(shown.notice.value?.text, startsWith('Could not put docs on'));
  });

  testWidgets('what is typed before the people are read is searched once '
      'they are', (tester) async {
    final reading = Completer<void>();
    final git = await pump(
      tester,
      pullRequestDetailOf(
        can: abilitiesOf(requestReviewers: true, searchReviewers: true),
      ),
      before: (git) => git
        ..gates['reviewerCandidates'] = reading
        ..reviewerChoices = const BridgeReviewerCandidates(
          candidates: [],
          truncated: true,
        )
        ..reviewerSearches['zo'] = const BridgeReviewerCandidates(
          candidates: [
            BridgeReviewerCandidate(
              reviewer: BridgeReviewer(id: 'u9', kind: 'user'),
              login: 'zoe',
              requested: false,
            ),
          ],
          truncated: false,
        ),
    );
    await tap(tester, find.text('Summary'));
    await tester.tap(find.byTooltip('Request a review'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.enterText(find.byKey(const Key('candidate search')), 'zo');
    await tester.pump(const Duration(milliseconds: 300));
    expect(git.calls, isEmpty);
    reading.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(git.calls, ['pr 7 reviewers zo']);
    expectOne(find.textContaining('zoe'));
  });

  testWidgets('people past the first page are searched on the host, and a '
      'viewer without the right is told why', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(
        can: abilitiesOf(
          requestReviewers: true,
          searchReviewers: true,
          label: false,
        ),
      ),
      before: (git) => git
        ..reviewerChoices = const BridgeReviewerCandidates(
          candidates: [],
          truncated: true,
        )
        ..reviewerSearches['zo'] = const BridgeReviewerCandidates(
          candidates: [
            BridgeReviewerCandidate(
              reviewer: BridgeReviewer(id: 'u9', kind: 'user'),
              login: 'zoe',
              name: 'Zoe Q',
              requested: false,
            ),
          ],
          truncated: false,
        ),
    );
    await tap(tester, find.text('Summary'));
    expectOne(
      find.byTooltip('Changing labels needs triage access on this repository'),
    );
    await tap(tester, find.byTooltip('Request a review'));
    final search = find.byKey(const Key('candidate search'));
    await tester.enterText(search, 'zo');
    await tester.pump(const Duration(milliseconds: 260));
    await tester.pumpAndSettle();
    expect(git.calls, ['pr 7 reviewers zo']);
    await tap(tester, find.textContaining('zoe'));
    git.failures['reviewerCandidates'] = StateError('offline');
    await tester.enterText(search, 'zoo');
    await tester.pump(const Duration(milliseconds: 260));
    await tester.pumpAndSettle();
    expectOne(find.textContaining('the host search failed'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(git.calls.last, 'pr 7 ask user:u9');
  });

  testWidgets('reactions stand on the description, comments and reviews', (
    tester,
  ) async {
    const heart = Reaction(
      content: 'heart',
      count: 1,
      actors: ['ann'],
      mine: false,
    );
    final git = await pump(
      tester,
      pullRequestDetailOf(can: abilitiesOf(react: true)),
      timeline: [
        eventOf('comment', 'ann', '01', text: 'Nice', id: 'c1'),
        eventOf('commit', 'bo', '02', text: 'Step'),
      ],
      before: (git) => git.bodyReactions = const [heart],
    );
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('❤️'));
    expect(git.calls, ['pr 7 react body heart true']);
    await tap(tester, find.text('Timeline'));
    expectOne(find.byTooltip('Add a reaction'));
    git.failures['reactToPullRequest'] = StateError('no');
    await tap(tester, find.byTooltip('Add a reaction'));
    await tap(tester, find.text('🎉'));
    expect(
      shown.notice.value?.text,
      startsWith('The reaction could not be saved'),
    );
    expectNone(find.text('🎉'));
  });

  testWidgets('on a page the pull request is checked out in a worktree or in '
      'the repository, and beside its thread it is not offered', (
    tester,
  ) async {
    final git = await pump(tester, pullRequestDetailOf(), onPage: true);
    await tap(tester, find.byKey(const Key('check out')));
    await tap(tester, find.text('In this repository'));
    expect(git.calls, [
      'check out https://github.com/o/r/pull/7 worktree=false',
    ]);
    await tap(tester, find.byKey(const Key('check out')));
    await tap(tester, find.text('In a separate worktree'));
    expect(git.calls.last, 'pr worktree https://github.com/o/r/pull/7');

    await tester.pumpWidget(const SizedBox.shrink());
    await pump(tester, pullRequestDetailOf());
    expectNone(find.byKey(const Key('check out')));
  });

  testWidgets('conflicts are resolved from the header', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(conflicting: true),
      onPage: true,
    );
    await tap(tester, find.text('Resolve conflicts'));
    expect(git.calls, ['pr worktree https://github.com/o/r/pull/7']);
    expect(
      shown.composerDrafts.composer.text,
      contains('Resolve the conflicts'),
    );
  });

  testWidgets('waiting workflows are approved on a second click', (
    tester,
  ) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(
        actions: const ['approve-workflows'],
        can: abilitiesOf(workflowApprovals: 2),
      ),
    );
    await tap(tester, find.text('Summary'));
    await tap(tester, find.text('Approve workflows to run'));
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Confirm approve?'));
    expect(git.calls, ['pr 7 approve-workflows merge=null']);
    expect(shown.notice.value?.text, 'Workflows approved');
  });

  testWidgets('Merge and Close are dimmed with the reason when the person may '
      'not do them', (tester) async {
    await pump(
      tester,
      pullRequestDetailOf(can: abilitiesOf(denied: const ['merge', 'close'])),
    );
    await tap(tester, find.byKey(const Key('pull request menu')));
    for (final label in ['Merge', 'Close pull request']) {
      final row = find.ancestor(
        of: find.text(label),
        matching: find.byTooltip('No write access'),
      );
      expectOne(row);
    }
  });

  testWidgets('Close with comment posts the comment first and closes only '
      'after it, once', (tester) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(actions: const ['close']),
    );
    final composer = find.byKey(const Key('pull request composer'));
    expectNone(find.text('Close with comment'));
    await tester.enterText(composer, 'Superseded');
    await tester.pump();
    git.failures['commentOnPullRequest'] = StateError('lost');
    await tap(tester, find.text('Close with comment'));
    await tap(tester, find.text('Confirm close?'));
    expect(git.calls, isEmpty);
    expectOne(find.text('Superseded'));
    git
      ..failures.clear()
      ..failures['runPullRequestAction'] = StateError('no');
    await tap(tester, find.text('Close with comment'));
    await tap(tester, find.text('Confirm close?'));
    expect(git.calls, ['pr 7 comment Superseded']);
    expectNone(find.text('Superseded'));

    await tester.pumpWidget(const SizedBox.shrink());
    final closed = await pump(
      tester,
      pullRequestDetailOf(state: 'closed', actions: const ['reopen']),
    );
    await tester.enterText(composer, 'Back');
    await tester.pump();
    await tap(tester, find.text('Reopen with comment'));
    expect(closed.calls, ['pr 7 comment Back', 'pr 7 reopen merge=null']);
  });

  testWidgets('maintainer edits are switched in the menu, which stays open', (
    tester,
  ) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(can: abilitiesOf(maintainerEdits: false)),
    );
    await openMore(tester);
    await tap(tester, find.text('Allow edits from maintainers'));
    expect(git.calls, ['pr 7 edit maintainers=true']);
    expectOne(find.text('Allow edits from maintainers'));
  });

  PullRequestStack stackOf({bool draft = false}) => PullRequestStack(
    number: 3,
    base: 'main',
    layers: [
      const StackLayer(
        number: 5,
        title: 'Ground',
        head: 'a',
        headSha: 's5',
        state: 'merged',
        draft: false,
      ),
      StackLayer(
        number: 6,
        title: 'Walls',
        head: 'b',
        headSha: 's6',
        state: 'open',
        draft: draft,
      ),
      const StackLayer(
        number: 7,
        title: 'Roof',
        head: 'c',
        headSha: 's7',
        state: 'open',
        draft: false,
      ),
      const StackLayer(
        number: 8,
        head: 'd',
        headSha: 's8',
        state: 'open',
        draft: false,
      ),
    ],
  );

  testWidgets('a stack merges through the layer shown at the heads shown, '
      'after a confirmation naming them, and rebases as a whole', (
    tester,
  ) async {
    final git = await pump(
      tester,
      pullRequestDetailOf(
        actions: const ['merge'],
        checksState: 'passing',
        can: abilitiesOf(stacks: true, stackRebase: true),
      ),
      stack: stackOf(),
    );
    expectNone(find.text('Squash and merge'));
    expectOne(find.text('3/4'));
    await tap(tester, find.text('Merge stack'));
    expectOne(find.text('Merge 2 pull requests?'));
    expectOne(find.text('Walls'));
    expectNone(find.text('Ground'));
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Merge stack').last);
    expect(git.calls, [
      'pr 7 merge merge=squash head=abc1234 stack=3:6@s6,7@s7',
    ]);

    await tap(tester, find.text('3/4'));
    expectOne(find.text('Stack #3'));
    expectOne(find.text('↳ main'));
    await tap(tester, find.text('Rebase stack'));
    expectOne(find.text('Rebase 3 pull requests?'));
    await tap(tester, find.text('Rebase stack').last);
    expect(
      git.calls.last,
      'pr 8 update-branch merge=null update=rebase stack=3:6@s6,7@s7,8@s8',
    );
  });

  testWidgets('a draft layer below keeps the stack from merging, and a failed '
      'lookup blocks the single merge until it is read again', (tester) async {
    final detail = pullRequestDetailOf(
      actions: const ['merge'],
      checksState: 'passing',
      can: abilitiesOf(stacks: true),
    );
    await pump(tester, detail, stack: stackOf(draft: true));
    await tap(tester, find.text('Merge stack'));
    expectNone(find.text('Merge 2 pull requests?'));
    await tap(tester, find.text('3/4'));
    expectOne(
      find.text('Every layer being merged must be open and ready for review.'),
    );

    await tester.pumpWidget(const SizedBox.shrink());
    final git = await pump(
      tester,
      detail,
      before: (git) => git.failures['pullRequestStack'] = StateError('no'),
    );
    await tap(tester, find.text('Squash and merge'));
    expectNone(find.text('Confirm merge?'));
    git.failures.clear();
    await tap(tester, find.text('Retry stack lookup'));
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls, ['pr 7 merge merge=squash head=abc1234']);
  });

  testWidgets('a running check leads with the stack auto-merge, and an armed '
      'one is cancelled for the stack', (tester) async {
    final can = abilitiesOf(stacks: true, stackAutoMerge: true);
    final git = await pump(
      tester,
      pullRequestDetailOf(
        actions: const ['merge', 'enable-auto-merge'],
        checksState: 'pending',
        can: can,
      ),
      stack: stackOf(),
    );
    await tap(tester, find.text('Auto-merge stack'));
    await tap(tester, find.text('Enable auto-merge'));
    expect(git.calls, [
      'pr 7 enable-auto-merge merge=squash head=abc1234 stack=3:6@s6,7@s7',
    ]);

    await tester.pumpWidget(const SizedBox.shrink());
    final armed = await pump(
      tester,
      pullRequestDetailOf(
        actions: const ['disable-auto-merge'],
        autoMerge: true,
        can: can,
      ),
      stack: stackOf(),
    );
    await tap(tester, find.text('3/4'));
    await tap(tester, find.text('Cancel stack auto-merge'));
    expect(armed.calls, ['pr 7 disable-auto-merge merge=null stack=3:']);
  });

  testWidgets('new commits are announced while reading, and until they are '
      'loaded a merge and a review still apply to the head shown', (
    tester,
  ) async {
    BridgePullRequestDetail at(String head) => pullRequestDetailOf(
      actions: const ['merge'],
      checksState: 'passing',
      headSha: head,
      author: 'ann',
      viewer: 'bo',
      can: abilitiesOf(),
    );
    final git = await pump(tester, at('abc1234567'), onPage: true);
    git.detail = at('def4567890');
    await tester.pump(const Duration(seconds: 61));
    await tester.pumpAndSettle();
    const notice =
        'New commits were pushed. A merge or review still applies to abc1234.';
    expectOne(find.text(notice));
    await tap(tester, find.byKey(const Key('approve')));
    await tap(tester, find.text('Confirm approve?'));
    expect(git.reviewedHeads, ['abc1234567']);
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls.last, 'pr 7 merge merge=squash head=abc1234567');
    expectOne(find.text(notice));

    await tap(tester, find.text('Load new commits'));
    expect(git.calls.last, 'pr 7 forget');
    expectNone(find.text(notice));
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls.last, 'pr 7 merge merge=squash head=def4567890');
  });

  testWidgets('Code stays at the head a review applies to until the new '
      'commits are loaded, also after an action and another commit', (
    tester,
  ) async {
    BridgePullRequestDetail at(String head) => pullRequestDetailOf(
      actions: const ['merge'],
      checksState: 'passing',
      headSha: head,
      can: abilitiesOf(),
    );
    final git = await pump(
      tester,
      at('abc1234567'),
      onPage: true,
      timeline: const [
        TimelineEvent(
          reactions: [],
          oid: 'c1',
          at: '2026-11-30T08:00:00.000Z',
          kind: 'commit',
          author: 'bo',
          text: 'First step',
        ),
      ],
      before: (git) => git
        ..changedFiles = [pullFileOf('src/read.rs')]
        ..pullRequestCommitFiles = {
          'c1': [pullFileOf('src/step.rs')],
        },
    );
    final read = find.textContaining('read.rs');
    final pushed = find.textContaining('pushed.rs');
    expect(read, findsWidgets);
    git
      ..detail = at('def4567890')
      ..changedFiles = [pullFileOf('src/pushed.rs')];
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls.last, 'pr 7 merge merge=squash head=abc1234567');
    expect(read, findsWidgets);
    expect(pushed, findsNothing);

    await tap(tester, find.text('All commits'));
    await tap(tester, find.text('First step'));
    expect(find.textContaining('step.rs'), findsWidgets);
    await tap(tester, find.text('First step'));
    await tap(tester, find.text('All commits'));
    expect(read, findsWidgets);
    expect(pushed, findsNothing);

    git.failures['pullRequestFiles'] = StateError('offline');
    await tap(tester, find.text('Load new commits'));
    expect(read, findsWidgets);
    expect(find.textContaining('still applies to abc1234'), findsOneWidget);

    await tap(tester, find.text('Load new commits'));
    expect(pushed, findsWidgets);
    expect(find.textContaining('still applies'), findsNothing);
  });

  testWidgets('Approve asks twice, then says You approved; without write '
      'access it says the approval does not count', (tester) async {
    final detail = pullRequestDetailOf(
      author: 'ann',
      viewer: 'Bo',
      can: abilitiesOf(approvalAdvisory: true),
    );
    final git = await pump(tester, detail);
    expectOne(find.byTooltip(approvalNote));
    await tap(tester, find.byKey(const Key('approve')));
    git.timeline = [eventOf('review', 'bo', '03', state: 'APPROVED')];
    await tap(tester, find.text('Confirm approve?'));
    expect(git.calls, ['pr 7 review approve ']);
    expectOne(find.text('You approved'));
    expectOne(find.byTooltip(approvalNote));

    await tester.enterText(
      find.byKey(const Key('pull request composer')),
      'One more',
    );
    await tester.pump();
    await tap(tester, find.text('Finish review'));
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('pull request composer')))
          .focusNode!
          .hasFocus,
      isTrue,
    );
  });

  test('the viewer’s own review counts only while it is the latest, current '
      'and complete', () {
    PullRequestActivity read(
      List<TimelineEvent> events, {
      bool truncated = false,
    }) => PullRequestActivity(
      events: events,
      reactions: const [],
      truncated: truncated,
    );
    final detail = pullRequestDetailOf(
      author: 'ann',
      viewer: 'bo',
      can: abilitiesOf(),
    );
    final approved = eventOf('review', 'bo', '03', state: 'APPROVED');
    expect(viewerReview(detail, read([approved])), ViewerReview.approved);
    expect(
      viewerReview(detail, read([approved, eventOf('commit', 'ann', '04')])),
      ViewerReview.approve,
    );
    expect(
      viewerReview(
        detail,
        read([approved, eventOf('review', 'bo', '05', state: 'DISMISSED')]),
      ),
      ViewerReview.approve,
    );
    expect(viewerReview(detail, read([approved], truncated: true)), isNull);
    expect(viewerReview(detail, null), isNull);
    expect(
      viewerReview(
        pullRequestDetailOf(author: 'Bo', viewer: 'bo', can: abilitiesOf()),
        read([]),
      ),
      isNull,
    );
    expect(
      viewerReview(
        pullRequestDetailOf(
          author: 'ann',
          viewer: 'bo',
          can: abilitiesOf(verdicts: ['comment']),
        ),
        read([]),
      ),
      isNull,
    );
  });
}
