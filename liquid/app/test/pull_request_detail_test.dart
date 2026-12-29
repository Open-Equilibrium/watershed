import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/armed_action.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/pull_request_actions.dart';
import 'package:liquid/src/agent/pull_request_guide.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_request_thread.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/diff/file_tile.dart';
import 'package:liquid/src/diff/review_comments.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';

const _pr = BranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'open',
  draft: false,
  base: 'main',
);

final aFile = pullFileOf(
  'src/a.rs',
  '@@ -1,2 +1,3 @@\n-old\n+new\n+more\n keep\n',
);

ThreadComment commentOf(String id, String body, {bool canEdit = false}) =>
    ThreadComment(
      reactions: const [],
      id: id,
      author: 'ann',
      body: body,
      at: '2026-12-01T10:00:00.000Z',
      canEdit: canEdit,
    );

BridgeReviewThread threadOf(
  String id, {
  required String path,
  required int line,
  String body = 'Rename it',
  String? more,
  bool resolved = false,
  bool canEdit = false,
  List<ThreadComment> others = const [],
}) => BridgeReviewThread(
  id: id,
  key: path,
  path: path,
  line: line,
  side: 'right',
  resolved: resolved,
  outdated: false,
  comments: [
    commentOf('$id-1', body, canEdit: canEdit),
    ...others,
  ],
  commentCount: more == null ? 1 : 2,
  more: more,
  canResolve: true,
);

final sendReply = inside(
  find.byKey(const ValueKey('t1')),
  find.widgetWithText(PrimaryButton, 'Reply'),
);

void main() {
  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late SessionState shown;
  late FakeAgentHost agent;

  Future<void> openMore(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('pull request menu')));

  Future<void> chooseMore(WidgetTester tester, String label) async {
    await openMore(tester);
    await tap(tester, find.text(label));
  }

  Future<FakeGit> pump(
    WidgetTester tester, {
    List<BridgePullRequestFile> files = const [],
    List<TimelineEvent> timeline = const [],
    BridgePullRequestDetail? detail,
    List<BridgeReviewThread> threads = const [],
    List<BridgeFileViewed> viewed = const [],
    bool inThread = false,
    bool guides = true,
    FakeGit? git,
    DiffSettings diff = const DiffSettings(),
  }) async {
    git ??= FakeGit();
    git
      ..changedFiles = [...files]
      ..timeline = [...timeline]
      ..threads = [...threads]
      ..viewed = [...viewed]
      ..detail ??= detail;
    final host = agent = FakeAgentHost(git: git)..session.gitBackend = git;
    host.hostSettingsValue = patchedHostSettings(
      settings: host.hostSettingsValue,
      patch: BridgeHostSettingsPatch(
        settleAfterOff: false,
        reviewGuides: guides,
      ),
    );
    final state = SessionState(host)..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await tester.pump();
    if (inThread) await state.openThread('thread-1', root: acmeRoot);
    shown = state;
    await pumpApp(
      tester,
      Scaffold(
        body: PullRequestView(
          key: ObjectKey(git),
          state: state,
          git: git,
          environment: fakeEnvironment,
          onRefresh: () async {},
          pr: _pr,
          detail: detail ?? pullRequestDetailOf(),
          diffSettings: DiffSettingsController(diff),
        ),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
    return git;
  }

  testWidgets('the Code tab shows every changed file with its lines, as '
      'T3\'s does, and Show file tree lists them by folder', (tester) async {
    await pump(tester, files: [aFile, pullFileOf('README.md')]);
    expectOne(find.text('src/a.rs'));
    expectOne(find.text('README.md'));
    expectOne(find.text('+2 −1'));
    expectOne(find.text('new'));
    expectOne(find.text('old'));
    expect(find.text('−'), findsWidgets);
    expectNone(find.text('a.rs'));
    await tap(tester, find.text('Show file tree'));
    expectOne(find.text('a.rs'));
    expectOne(find.text('src'));
    await tap(tester, find.text('Hide file tree'));
    expectNone(find.text('a.rs'));
  });

  testWidgets('↑ and ↓ choose a file of the Code tab, ← and → fold its folder, '
      'and a reply keeps the keys typed in it', (tester) async {
    await pump(
      tester,
      files: [aFile, pullFileOf('README.md')],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
    );
    await tap(tester, find.text('Show file tree'));
    for (
      var tabs = 0;
      tabs < 40 && FocusManager.instance.primaryFocus?.debugLabel != 'files';
      tabs++
    ) {
      await key(tester, .tab);
    }
    final folded = inside(find.byType(FileTile), find.text('a.rs'));
    for (final (step, name) in <(LogicalKeyboardKey, String)>[
      (.arrowDown, 'a.rs'),
      (.arrowDown, 'README.md'),
      (.arrowUp, 'a.rs'),
    ]) {
      await key(tester, step);
      expect(
        tester.getSemantics(inside(find.byType(FileTile), find.text(name))),
        isSemantics(isSelected: true, isLiveRegion: true),
      );
      final ring = inside(find.byType(FileTile), find.byType(FocusRing));
      expect(tester.widget<FocusRing>(ring).shown, isTrue);
    }
    await key(tester, .arrowLeft);
    expectNone(folded);
    await key(tester, .arrowRight);
    expectOne(folded);

    final reply = find.byKey(const Key('thread reply t1'));
    await typeInto(tester, reply, 'Done');
    await key(tester, .arrowLeft);
    expectOne(folded);
    expect(textIn(tester, reply).controller.selection.baseOffset, 3);
    await tap(tester, find.text('Hide file tree'));
  });

  testWidgets('the Code tab hides whitespace changes and test files, folds '
      'every file and shows one commit at a time, with the conversations '
      'listed apart', (tester) async {
    final spaced = pullFileOf(
      'src/b.rs',
      '@@ -1,2 +1,2 @@\n-  indented\n-before\n+indented\n+after\n',
    );
    final git = await pump(
      tester,
      files: [spaced, pullFileOf('test/b_test.rs')],
      threads: [threadOf('t1', path: 'src/b.rs', line: 2)],
      diff: const DiffSettings(hideWhitespace: true),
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
    );
    expectOne(find.text('indented'));
    expectNone(find.text('  indented'));
    expectOne(find.text('before'));
    await tap(tester, find.text('Hide whitespace changes'));
    expectOne(find.text('  indented'));

    await tap(tester, find.text('Hide test files'));
    expectNone(find.text('test/b_test.rs'));
    await tap(tester, find.text('· 1 test file hidden'));
    expectOne(find.text('test/b_test.rs'));

    await tap(tester, find.text('Collapse all files'));
    expectNone(find.text('after'));
    await tap(tester, find.text('Expand all files'));
    expectOne(find.text('after'));

    expectNone(find.text('Conversations not on the current diff'));
    git.pullRequestCommitFiles = {
      'c1': [
        pullFileOf(
          'src/b.rs',
          '@@ -0,0 +1,2 @@\n+line of src/b.rs\n+second line\n',
        ),
      ],
    };
    await tap(tester, find.text('All commits'));
    await tap(tester, find.text('First step'));
    expect(git.calls, ['pr 7 files c1']);
    expectOne(find.text('line of src/b.rs'));
    expectNone(find.text('after'));
    expectOne(find.text('Conversations not on the current diff'));
  });

  testWidgets('a diff longer than the pages Liquid reads says so', (
    tester,
  ) async {
    final git = FakeGit()..moreFiles = true;
    await pump(tester, files: [aFile], git: git);
    expectOne(
      find.text(
        'Only the first part of this diff was loaded. Open it in the browser '
        'to see the rest.',
      ),
    );
  });

  testWidgets('Viewed ticks a file on the host and folds it, the count reads '
      'n / m viewed, and Shift-click ticks the files between', (tester) async {
    final git = await pump(
      tester,
      files: [aFile, pullFileOf('src/b.rs'), pullFileOf('src/c.rs')],
      viewed: const [BridgeFileViewed(key: 'src/b.rs', state: 'dismissed')],
      detail: pullRequestDetailOf(viewedFiles: 'host'),
    );
    expectOne(find.text('0 / 3 viewed'));
    expectOne(find.text('Changed'));
    await tap(tester, find.byKey(const Key('viewed src/a.rs')));
    expect(git.calls, contains('pr 7 viewed src/a.rs=true'));
    expectOne(find.text('1 / 3 viewed'));
    expectNone(find.text('new'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tap(tester, find.byKey(const Key('viewed src/c.rs')));
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(git.calls, contains('pr 7 viewed src/b.rs=true src/c.rs=true'));
    expectOne(find.text('3 / 3 viewed'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tap(tester, find.byKey(const Key('viewed src/c.rs')));
    await tester.sendKeyUpEvent(.shiftLeft);
    expectOne(find.text('2 / 3 viewed'));
  });

  testWidgets('a review thread shows under its line and pages, answers and '
      'resolves on the host; one off the diff is listed apart', (tester) async {
    final git = await pump(
      tester,
      files: [aFile],
      threads: [
        threadOf('t1', path: 'src/a.rs', line: 2, more: 'next'),
        threadOf('t2', path: 'gone.rs', line: 5, body: 'Old remark'),
      ],
    );
    git.threadPage = BridgeThreadPage(comments: [commentOf('c9', 'Second')]);
    expectOne(find.text('Rename it'));
    expectOne(find.text('Open · 2 comments'));
    expectOne(find.text('Conversations not on the current diff'));
    expectOne(find.text('Old remark'));
    await tap(tester, find.text('Load more comments'));
    expect(git.calls, contains('pr 7 thread t1 more next'));
    expectOne(find.text('Second'));
    await typeInto(tester, find.byKey(const Key('thread reply t1')), 'Done');
    await tap(tester, sendReply);
    expect(git.calls, contains('pr 7 thread t1 reply Done'));
    await tap(tester, find.byKey(const Key('thread resolve t1')));
    expect(git.calls, contains('pr 7 thread t1 resolved=true'));
  });

  testWidgets('Fix puts the finding and the pull request in this thread\'s '
      'composer, and Add to chat adds the conversation', (tester) async {
    await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
      inThread: true,
    );
    await tap(tester, find.text('Fix'));
    expect(
      shown.composerDrafts.composer.text,
      startsWith(
        'Fix the review finding attached to this message. It is attached on '
        'the line it was written against.\nWork on its branch',
      ),
    );
    final chips = shown.thread.diff.comments;
    expect(chips.value.map(reviewCommentLabel), ['#7', '#7 a.rs L2']);
    expect(chips.value.last.text, 'ann: Rename it');
    chips.value = const [];
    await tap(tester, find.text('Add to chat'));
    expect(chips.value.map(reviewCommentLabel), ['#7', '#7 a.rs L2']);
  });

  testWidgets('Fix in a thread prepares a checkout for a pull request that is '
      'not this thread\'s', (tester) async {
    final git = await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
    );
    await tap(tester, find.text('Fix in a thread'));
    expect(git.calls, ['pr worktree https://github.com/o/r/pull/7']);
    expect(shown.thread.worktree.value, '/worktrees/pr');
    expect(
      shown.composerDrafts.composer.text,
      contains('Work in the prepared checkout'),
    );
    expect(shown.thread.diff.comments.value, hasLength(2));
  });

  testWidgets('your own comment is edited on the host when the host allows '
      'it', (tester) async {
    var git = await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2, canEdit: true)],
      detail: pullRequestDetailOf(editComment: true),
    );
    await tap(tester, find.byTooltip('Edit comment'));
    final edit = find.byKey(const Key('edit t1-1'));
    await typeInto(tester, edit, 'a' * (commentMaxLength + 1));
    expect(textIn(tester, edit).controller.text, hasLength(commentMaxLength));
    await typeInto(tester, edit, 'Renamed');
    await tap(tester, find.text('Save'));
    expect(git.calls, ['pr 7 comment t1-1 edit Renamed']);
    expectOne(find.text('Renamed'));

    git = await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2, canEdit: true)],
    );
    expectNone(find.byTooltip('Edit comment'));
  });

  testWidgets('the … menu asks, explains and fixes the findings through the '
      'composer', (tester) async {
    var git = await pump(
      tester,
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
      inThread: true,
    );
    final chips = shown.thread.diff.comments;
    await chooseMore(tester, 'Ask a question');
    expect(chips.value.single.text, endsWith('unless asked to.'));
    expect(shown.composerDrafts.composer.text, isEmpty);
    await chooseMore(tester, 'Explain this PR');
    expect(shown.composerDrafts.composer.text, 'Explain this pull request.');
    chips.value = const [];
    await chooseMore(tester, 'Fix findings in this thread');
    expect(
      shown.composerDrafts.composer.text,
      contains('verify each valid finding'),
    );
    expect(chips.value.map(reviewCommentLabel), ['#7', '#7 a.rs L2']);

    git = await pump(
      tester,
      detail: pullRequestDetailOf(
        checks: const [PullRequestCheck(name: 'lint', status: 'failure')],
      ),
    );
    await chooseMore(tester, 'Fix findings in a thread');
    expect(git.calls, ['pr worktree https://github.com/o/r/pull/7']);
    expect(
      shown.composerDrafts.composer.text,
      contains('Failing checks:\n> lint'),
    );
  });

  testWidgets('a checkout that finishes after its new thread moved to another '
      'project leaves that thread alone', (tester) async {
    final git = await pump(
      tester,
      detail: pullRequestDetailOf(
        checks: const [PullRequestCheck(name: 'lint', status: 'failure')],
      ),
    );
    final gate = git.worktreeGate = Completer<void>();
    await chooseMore(tester, 'Fix findings in a thread');
    shown.chooseStartRoot('/work/other');
    gate.complete();
    await tester.pumpAndSettle();
    expect(shown.thread.worktree.value, isNull);
    expect(shown.composerDrafts.composer.text, isEmpty);
    expect(shown.notices.value.last.text, contains('moved to another project'));
  });

  BridgeGuideStop stopOf(String title, {String shown = 'src/a.rs'}) =>
      BridgeGuideStop(
        title: title,
        summary: 'Why $title matters',
        attentionKind: 'risk',
        attentionNote: 'Check the error path',
        excerpts: [
          BridgeGuideExcerpt(
            key: 'src/a.rs',
            path: shown,
            side: 'new',
            start: 1,
            end: 2,
            caption: 'The new call',
          ),
        ],
        files: const [],
        notes: const [],
        questions: const ['Is the old path still reached?'],
      );

  testWidgets('the Guide tab and Write guide show only while the host has '
      'Review guides switched on', (tester) async {
    final git = await pump(tester, files: [aFile], guides: false);
    expectNone(find.text('Guide'));
    await openMore(tester);
    expectNone(find.text('Write guide'));
    await key(tester, .escape);
    Future<void> switched(bool on) async {
      await agent.updateHostSettings(
        BridgeHostSettingsPatch(settleAfterOff: false, reviewGuides: on),
      );
      shown.sourceControlSaved.value++;
      await tester.pumpAndSettle();
    }

    await switched(true);
    await tap(tester, find.text('Guide'));
    expectOne(find.text('No review guide yet'));
    await switched(false);
    expectNone(find.text('Guide'));
    expectNone(find.text('No review guide yet'));
    expect(git.calls, isEmpty);
  });

  testWidgets('the Guide tab tours the stops and writes a guide on the host', (
    tester,
  ) async {
    var git = await pump(tester, files: [aFile]);
    await tap(tester, find.text('Guide'));
    expectOne(find.text('No review guide yet'));
    await tap(tester, find.text('Write guide'));
    expect(git.calls, ['pr 7 guide']);

    final host = FakeGit()
      ..changedFiles = [aFile]
      ..guide = BridgeReviewGuide(
        guide: BridgeGuide(
          headSha: 'old1234',
          generatedAt: '2026-12-01T10:00:00.000Z',
          stops: [stopOf('Parsing'), stopOf('Saving')],
        ),
        currentHeadSha: 'abc1234',
      );
    git = await pump(tester, files: [aFile], git: host);
    await tap(tester, find.text('Guide'));
    expectOne(find.text('Stop 1'));
    expectOne(find.text('Parsing'));
    expectOne(find.text('A risk to judge'));
    expectOne(find.text('The new call'));
    expectOne(find.text('new'));
    expect(find.text('+'), findsWidgets);
    expectOne(find.text('Is the old path still reached?'));
    expectOne(find.text('Written before the latest push.'));
    await tap(tester, find.text('Next: Saving'));
    expectOne(find.text('Stop 2'));
    await tap(tester, find.text('Rewrite'));
    expect(git.calls, ['pr 7 guide']);
    await tap(tester, find.text('Finish review'));
    expectOne(find.text('src/a.rs'));
  });

  testWidgets('Open in Code goes to the excerpt\'s file', (tester) async {
    await pump(
      tester,
      files: [
        for (var n = 0; n < 12; n++) pullFileOf('docs/f$n.md'),
        aFile,
        for (var n = 12; n < 30; n++) pullFileOf('docs/f$n.md'),
      ],
      git: FakeGit()
        ..guide = BridgeReviewGuide(
          guide: BridgeGuide(
            headSha: 'abc1234',
            generatedAt: '2026-12-01T10:00:00.000Z',
            stops: [stopOf('Parsing', shown: 'src/a<U+202E>.rs')],
          ),
          currentHeadSha: 'abc1234',
        ),
    );
    await tap(tester, find.text('Guide'));
    await tap(tester, find.text('Open in Code'));
    await tester.pumpAndSettle();
    final more = tester.getRect(find.text('more'));
    expect(more.top, greaterThan(0));
    expect(more.top, lessThan(900));
  });

  testWidgets('the guide says a rewrite failed only for the current head', (
    tester,
  ) async {
    BridgeReviewGuide guideOf({String? written, required String failedOn}) =>
        BridgeReviewGuide(
          guide: written == null
              ? null
              : BridgeGuide(
                  headSha: written,
                  generatedAt: '2026-12-01T10:00:00.000Z',
                  stops: [stopOf('Parsing')],
                ),
          run: BridgeGuideRun(
            failed: true,
            headSha: failedOn,
            at: '2026-12-01T11:00:00.000Z',
          ),
          currentHeadSha: 'abc1234',
        );
    Future<void> show(BridgeReviewGuide guide) async {
      await pump(tester, files: [aFile], git: FakeGit()..guide = guide);
      await tap(tester, find.text('Guide'));
    }

    await show(guideOf(written: 'abc1234', failedOn: 'abc1234'));
    expectOne(find.text('Could not rewrite this guide.'));
    await show(guideOf(written: 'old1234', failedOn: 'old1234'));
    expectOne(find.text('Written before the latest push.'));
    await show(guideOf(failedOn: 'old1234'));
    expectOne(find.text('Write guide'));
    await show(guideOf(failedOn: 'abc1234'));
    expectOne(find.text('Could not write a review guide'));
  });

  testWidgets('the guide quotes the whole change, whichever commit Code '
      'shows, and stays readable when the diff fails', (tester) async {
    final guide = BridgeReviewGuide(
      guide: BridgeGuide(
        headSha: 'abc1234',
        generatedAt: '2026-12-01T10:00:00.000Z',
        stops: [stopOf('Parsing')],
      ),
      currentHeadSha: 'abc1234',
    );
    final git = await pump(
      tester,
      files: [aFile],
      git: FakeGit()..guide = guide,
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
    );
    git.pullRequestCommitFiles = {
      'c1': [pullFileOf('src/only.rs')],
    };
    await tap(tester, find.text('All commits'));
    await tap(tester, find.text('First step'));
    await tap(tester, find.text('Guide'));
    expectOne(find.text('The new call'));
    expectNone(find.text('This file is not in the loaded diff.'));

    await pump(
      tester,
      files: [aFile],
      git: FakeGit()
        ..guide = guide
        ..failures['pullRequestFiles'] = Exception('offline'),
    );
    await tap(tester, find.text('Guide'));
    expectOne(find.text('Parsing'));
    expectOne(
      find.text('The diff could not be loaded, so excerpts are missing.'),
    );
  });

  testWidgets('a guide being written is read every five seconds until it is '
      'ready', (tester) async {
    final git = FakeGit()
      ..guide = const BridgeReviewGuide(
        run: BridgeGuideRun(
          failed: false,
          headSha: 'abc1234',
          at: '2026-12-01T10:00:00.000Z',
        ),
        currentHeadSha: 'abc1234',
      );
    await pump(tester, files: [aFile], git: git);
    await tap(tester, find.text('Guide'));
    expectOne(find.text('Writing a review guide'));
    git.guide = BridgeReviewGuide(
      guide: BridgeGuide(
        headSha: 'abc1234',
        generatedAt: '2026-12-01T10:05:00.000Z',
        stops: [stopOf('Parsing')],
      ),
      currentHeadSha: 'abc1234',
    );
    await tester.pump(guidePollEvery);
    await tester.pump();
    expectOne(find.text('Parsing'));
    expect(
      shown.notices.value.map((notice) => notice.text),
      contains('Review guide ready'),
    );
  });

  testWidgets('resolved conversations on a line fold into one pill that '
      'shows and hides them all', (tester) async {
    await pump(
      tester,
      files: [aFile],
      threads: [
        threadOf('t1', path: 'src/a.rs', line: 2, body: 'Still open'),
        threadOf('t2', path: 'src/a.rs', line: 2, resolved: true),
        threadOf('t3', path: 'src/a.rs', line: 2, resolved: true),
      ],
    );
    expectOne(find.text('Still open'));
    expectNone(find.text('Resolved · 1 comment'));
    await tap(tester, find.byTooltip('2 resolved conversations'));
    expect(find.text('Resolved · 1 comment'), findsNWidgets(2));
    await tap(tester, find.byTooltip('2 resolved conversations'));
    expectNone(find.text('Resolved · 1 comment'));
    expectOne(find.text('Still open'));
  });

  testWidgets('a line comment waits as pending and goes with the review', (
    tester,
  ) async {
    final git = await pump(tester, files: [aFile]);
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.pumpAndSettle();
    await typeInto(
      tester,
      find.byKey(const Key('diff-comment-field')),
      'Rename',
    );
    await tap(tester, find.text('Add to review'));
    expectNone(find.byKey(const Key('diff-comment-field')));
    expectOne(find.text('Pending. Sent when you submit the review'));
    await typeInto(
      tester,
      find.byKey(const Key('pull request composer')),
      'Two notes',
    );
    await tap(tester, find.text('Submit review (1)'));
    expect(git.calls, contains('pr 7 review comment Two notes'));
    final sent = git.reviewed.single.single;
    expect(
      (sent.key, sent.position.side, sent.position.newLine, sent.body),
      ('src/a.rs', BridgeLineSide.added, 2, 'Rename'),
    );
    expectNone(find.text('Pending. Sent when you submit the review'));
  });

  testWidgets('the Timeline tab lists commits, comments and reviews in order', (
    tester,
  ) async {
    await pump(
      tester,
      timeline: const [
        TimelineEvent(
          reactions: [],
          at: '2026-11-30T08:00:00.000Z',
          kind: 'commit',
          author: 'bo',
          text: 'Fix tests',
          state: null,
        ),
        TimelineEvent(
          reactions: [],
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
      await typeInto(tester, find.byType(TextField), 'Looks good');
      await tap(tester, find.text('Send'));
      expect(git.calls, contains('pr 7 comment Looks good'));

      await tap(tester, find.text('Approve'));
      await typeInto(tester, find.byType(TextField), 'Ship it');
      await tap(tester, find.text('Send'));
      expect(git.calls, contains('pr 7 review approve Ship it'));
    },
  );

  testWidgets('passing checks merge with the method on a second click, which '
      'Escape, three seconds or a window out of focus disarm', (tester) async {
    final git = await pump(
      tester,
      detail: pullRequestDetailOf(actions: ['merge'], checksState: 'passing'),
    );
    await tap(tester, find.text('Squash and merge'));
    expect(git.calls, isEmpty);
    await tester.sendKeyEvent(.escape);
    await tester.pump();
    await tap(tester, find.text('Squash and merge'));
    await tester.pump(closeConfirmWindow);
    await tap(tester, find.text('Squash and merge'));
    tester.binding
      ..handleAppLifecycleStateChanged(.inactive)
      ..handleAppLifecycleStateChanged(.resumed);
    await tester.pump();
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls, ['pr 7 merge merge=squash head=abc1234']);
  });

  testWidgets('a merge is pinned to the head that was shown when it was '
      'chosen', (tester) async {
    final git = await pump(tester);
    await runPullRequestActionFor(
      shown,
      git,
      pullRequestDetailOf(),
      'merge',
      mergeMethod: 'squash',
      shownHead: 'seen123',
      refresh: () async {},
    );
    expect(git.calls, contains('pr 7 merge merge=squash head=seen123'));
  });

  testWidgets('pending checks arm auto-merge, Merge now merges anyway, and an '
      'armed one shows its badge and turns off', (tester) async {
    var git = await pump(
      tester,
      detail: pullRequestDetailOf(
        actions: ['merge', 'enable-auto-merge'],
        autoMerge: false,
        checksState: 'pending',
      ),
    );
    await tap(tester, find.text('Auto-merge (squash and merge)'));
    await tap(tester, find.text('Confirm auto-merge?'));
    expect(git.calls, ['pr 7 enable-auto-merge merge=squash head=abc1234']);
    await chooseMore(tester, 'Merge now');
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls.last, 'pr 7 merge merge=squash head=abc1234');

    git = await pump(
      tester,
      detail: pullRequestDetailOf(
        actions: ['merge', 'disable-auto-merge'],
        autoMerge: true,
        autoMergeMethod: 'squash',
        checksState: 'pending',
      ),
    );
    expectOne(
      find.byTooltip(
        'Auto-merge (squash and merge): the host will merge this on its own '
        'once its requirements are met',
      ),
    );
    await chooseMore(tester, 'Disable auto-merge');
    expect(git.calls, ['pr 7 disable-auto-merge merge=null']);
  });

  testWidgets('the … menu picks the merge method, and a merged pull request '
      'reverts after a second click', (tester) async {
    var git = await pump(
      tester,
      detail: pullRequestDetailOf(
        actions: ['merge'],
        mergeMethods: ['squash', 'rebase'],
      ),
    );
    await chooseMore(tester, 'Rebase and merge');
    await tap(tester, find.text('Rebase and merge'));
    await tap(tester, find.text('Confirm merge?'));
    expect(git.calls, ['pr 7 merge merge=rebase head=abc1234']);

    git = await pump(
      tester,
      detail: pullRequestDetailOf(state: 'merged', actions: ['revert']),
    );
    await chooseMore(tester, 'Revert changes');
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Confirm revert?'));
    expect(git.calls, ['pr 7 revert merge=null']);
  });

  testWidgets('a draft offers Ready for review; the … menu converts an open '
      'one to a draft and copies its link and number', (tester) async {
    final copied = recordClipboard(tester);
    var git = await pump(
      tester,
      detail: pullRequestDetailOf(draft: true, actions: ['ready', 'draft']),
    );
    await tap(tester, find.text('Ready for review'));
    expect(git.calls, contains('pr 7 ready merge=null'));

    git = await pump(tester, detail: pullRequestDetailOf(actions: ['draft']));
    await chooseMore(tester, 'Convert to draft');
    expect(git.calls, contains('pr 7 draft merge=null'));
    await chooseMore(tester, 'Copy link');
    await chooseMore(tester, 'Copy PR number');
    expect(copied, ['https://github.com/o/r/pull/7', '#7']);
  });

  testWidgets('Close asks again in the menu, Confirm close?, and a closed one '
      'reopens', (tester) async {
    var git = await pump(
      tester,
      detail: pullRequestDetailOf(actions: ['close']),
    );
    await chooseMore(tester, 'Close pull request');
    expect(git.calls, isEmpty);
    await tap(tester, find.text('Confirm close?'));
    expect(git.calls, contains('pr 7 close merge=null'));

    git = await pump(
      tester,
      detail: pullRequestDetailOf(state: 'closed', actions: ['reopen']),
    );
    await openMore(tester);
    expectNone(find.text('Close pull request'));
    await tap(tester, find.text('Reopen pull request'));
    expect(git.calls, contains('pr 7 reopen merge=null'));
  });

  testWidgets('Delete branch on a merged pull request asks first', (
    tester,
  ) async {
    final git = await pump(
      tester,
      detail: pullRequestDetailOf(state: 'merged', actions: ['delete-branch']),
    );
    await chooseMore(tester, 'Delete branch');
    expectOne(find.text('Delete branch feature?'));
    await tap(tester, find.text('Cancel'));
    expect(git.calls, isEmpty);
    await chooseMore(tester, 'Delete branch');
    await tap(
      tester,
      find.descendant(
        of: find.byType(ActionDialog),
        matching: find.text('Delete branch'),
      ),
    );
    expect(git.calls, contains('pr 7 delete-branch merge=null'));
  });

  testWidgets('a branch behind its base offers T3\'s Update branch and '
      'Update with rebase', (tester) async {
    final git = await pump(
      tester,
      detail: pullRequestDetailOf(
        updateMethods: ['merge', 'rebase'],
        behindBy: 2,
      ),
    );
    await tap(tester, find.byKey(const Key('pull request behind')));
    expectOne(find.text('This branch is out-of-date with main by 2 commits.'));
    await tap(tester, find.text('Update with rebase'));
    expect(git.calls, contains('pr 7 update-branch merge=null update=rebase'));
  });

  testWidgets('ticks the host keeps load once the detail arrives, and a tick '
      'that fails to save is undone with its fold', (tester) async {
    final git = FakeGit()
      ..changedFiles = [aFile]
      ..viewed = const [BridgeFileViewed(key: 'src/a.rs', state: 'viewed')];
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    Future<void> show(BridgePullRequestDetail? detail) => pumpApp(
      tester,
      Scaffold(
        body: PullRequestView(
          state: state,
          git: git,
          environment: fakeEnvironment,
          onRefresh: () async {},
          pr: _pr,
          detail: detail,
        ),
      ),
      size: const Size(800, 900),
    );
    await show(null);
    await tester.pumpAndSettle();
    await show(pullRequestDetailOf(viewedFiles: 'host'));
    await tester.pumpAndSettle();
    expectOne(find.text('1 / 1 viewed'));
    expectNone(find.text('new'));

    git.failures['setPullRequestViewed'] = StateError('offline');
    await tap(tester, find.byKey(const Key('viewed src/a.rs')));
    expectOne(find.text('1 / 1 viewed'));
    expectNone(find.text('new'));
  });

  testWidgets('Refresh reads the files, Viewed ticks and threads again', (
    tester,
  ) async {
    final git = await pump(
      tester,
      files: [aFile],
      viewed: const [BridgeFileViewed(key: 'src/a.rs', state: 'viewed')],
      detail: pullRequestDetailOf(viewedFiles: 'host'),
    );
    expectNone(find.text('old'));
    git
      ..changedFiles = [pullFileOf('src/a.rs'), pullFileOf('src/b.rs')]
      ..viewed = const [BridgeFileViewed(key: 'src/b.rs', state: 'viewed')]
      ..threads = [threadOf('t1', path: 'src/a.rs', line: 1)];
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('src/b.rs'));
    expectOne(find.text('line of src/a.rs'));
    expectNone(find.text('old'));
    expectOne(find.text('1 / 2 viewed'));
    expectOne(find.text('Rename it'));
  });

  Future<void> writeComment(WidgetTester tester, String text) async {
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.pumpAndSettle();
    await typeInto(tester, find.byKey(const Key('diff-comment-field')), text);
    await tap(tester, find.text('Add to review'));
  }

  Future<(SessionState, FakeGit)> pumpTab(
    WidgetTester tester, {
    List<BridgeReviewThread> threads = const [],
    BridgePullRequestDetail? detail,
  }) async {
    final git = FakeGit(status: gitStatusOf(pullRequest: _pr))
      ..detail = detail
      ..changedFiles = [aFile]
      ..threads = [...threads];
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    state.thread.git.value = GitState(git, onError: (_, _) {});
    await pumpApp(
      tester,
      Scaffold(body: PullRequestTab(state: state)),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
    return (state, git);
  }

  testWidgets('pending line comments outlive opening another thread', (
    tester,
  ) async {
    final (state, git) = await pumpTab(tester);
    await writeComment(tester, 'Rename');
    expectOne(find.text('Submit review (1)'));

    final thread = state.thread.git.value;
    state.thread.git.value = GitState(FakeGit(), onError: (_, _) {});
    thread.dispose();
    await tester.pumpAndSettle();
    expectNone(find.text('Submit review (1)'));

    state.thread.git.value = GitState(git, onError: (_, _) {});
    await tester.pumpAndSettle();
    expectOne(find.text('Submit review (1)'));
    expectOne(find.text('Pending. Sent when you submit the review'));
  });

  testWidgets('a branch that moves to another pull request shows its files', (
    tester,
  ) async {
    final (_, git) = await pumpTab(tester);
    expectOne(find.text('src/a.rs'));
    git
      ..changedFiles = [pullFileOf('other.rs')]
      ..change(
        gitStatusOf(
          pullRequest: const BranchPullRequest(
            number: 8,
            title: 'Another',
            url: 'https://github.com/o/r/pull/8',
            state: 'open',
            draft: false,
            base: 'main',
          ),
        ),
      );
    await tester.pumpAndSettle();
    expect(find.text('other.rs'), findsWidgets);
    expectNone(find.text('src/a.rs'));
  });

  testWidgets('Viewed ticks stay when another tab was open in between', (
    tester,
  ) async {
    await pump(
      tester,
      files: [aFile],
      detail: pullRequestDetailOf(viewedFiles: 'host'),
    );
    await tap(tester, find.byKey(const Key('viewed src/a.rs')));
    expectOne(find.text('1 / 1 viewed'));
    await tap(tester, find.text('Summary'));
    expectNone(find.text('1 / 1 viewed'));
    await tap(tester, find.text('Code'));
    expectOne(find.text('1 / 1 viewed'));
    expectNone(find.text('new'));
  });

  testWidgets('after a refresh a pending comment stands on the line it is '
      'sent to, or apart when the diff lost that line', (tester) async {
    final git = await pump(tester, files: [aFile]);
    await writeComment(tester, 'Rename');
    final pending = find.text('Pending. Sent when you submit the review');

    git.changedFiles = [
      pullFileOf(
        'src/a.rs',
        '@@ -0,0 +1,4 @@\n+first\n+second\n+third\n+fourth\n',
      ),
    ];
    await chooseMore(tester, 'Refresh');
    final at = tester.getTopLeft(pending).dy;
    expect(at, greaterThan(tester.getTopLeft(find.text('second')).dy));
    expect(at, lessThan(tester.getTopLeft(find.text('third')).dy));

    git.changedFiles = [pullFileOf('src/a.rs', '@@ -0,0 +9 @@\n+ninth\n')];
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('Pending comments not on the current diff'));
    expectOne(find.text('src/a.rs:2'));
    await tap(tester, find.byTooltip('Discard this comment'));
    expectNone(pending);
    expectNone(find.text('Submit review (1)'));
  });

  testWidgets('a reply and an action that end after the view closed are not '
      'reported as failed', (tester) async {
    final git = FakeGit()
      ..changedFiles = [aFile]
      ..threads = [threadOf('t1', path: 'src/a.rs', line: 2)];
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: PullRequestView(
          state: state,
          git: git,
          environment: fakeEnvironment,
          onRefresh: () async {},
          pr: _pr,
          detail: pullRequestDetailOf(draft: true, actions: ['ready']),
        ),
      ),
      size: const Size(800, 900),
    );
    await tester.pumpAndSettle();
    final reply = git.gates['replyToPullRequestThread'] = Completer<void>();
    final action = git.gates['runPullRequestAction'] = Completer<void>();
    await typeInto(tester, find.byKey(const Key('thread reply t1')), 'Done');
    await tester.tap(sendReply);
    await tester.tap(find.text('Ready for review'));
    await tester.pump();
    await pumpApp(tester, const SizedBox());
    reply.complete();
    action.complete();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(state.notices.value.where((n) => n.level == .error), isEmpty);
  });

  testWidgets('a line comment written while a review is sent stays pending', (
    tester,
  ) async {
    final git = await pump(tester, files: [aFile]);
    await writeComment(tester, 'Rename');
    final sending = git.gates['submitPullRequestReview'] = Completer<void>();
    await tap(tester, find.text('Submit review (1)'));
    await writeComment(tester, 'And document it');
    await tap(tester, find.text('Submit review (2)'));
    sending.complete();
    await tester.pumpAndSettle();
    expect(git.reviewed.single.single.body, 'Rename');
    expectNone(find.text('Rename'));
    expectOne(find.text('And document it'));
    expectOne(find.text('Submit review (1)'));
  });

  testWidgets('conversations that cannot be read again stay and are reported', (
    tester,
  ) async {
    final (state, git) = await pumpTab(
      tester,
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
    );
    expectOne(find.text('Rename it'));
    git.failures['pullRequestThreads'] = StateError('offline');
    await typeInto(
      tester,
      find.byKey(const Key('pull request composer')),
      'Looks good',
    );
    await tap(tester, find.text('Send'));
    expectOne(find.text('Rename it'));
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(startsWith('Could not load the conversations of #7.')),
    );
  });

  testWidgets('a reply and a line comment being typed stay through a refresh '
      'and a folded file', (tester) async {
    final git = await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
    );
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.pumpAndSettle();
    final comment = find.byKey(const Key('diff-comment-field'));
    final reply = find.byKey(const Key('thread reply t1'));
    await typeInto(tester, comment, 'Rename it here');
    await typeInto(tester, reply, 'Done in the next push');
    git.changedFiles = [aFile];
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('Rename it here'));
    expectOne(find.text('Done in the next push'));
    await tap(tester, find.text('src/a.rs'));
    expectNone(reply);
    await tap(tester, find.text('src/a.rs'));
    expectOne(find.text('Rename it here'));
    expectOne(find.text('Done in the next push'));
    await tap(tester, sendReply);
    expectNone(find.text('Done in the next push'));
  });

  testWidgets('a reply never takes over the text of an edited comment that is '
      'gone', (tester) async {
    final git = await pump(
      tester,
      detail: pullRequestDetailOf(editComment: true),
      files: [aFile],
      threads: [
        threadOf(
          't1',
          path: 'src/a.rs',
          line: 2,
          others: [commentOf('t1-2', 'Or drop it', canEdit: true)],
        ),
      ],
    );
    await tap(tester, find.byTooltip('Edit comment'));
    expect(textIn(tester, find.byKey(const Key('edit t1-2'))), isNotNull);
    git.threads = [threadOf('t1', path: 'src/a.rs', line: 2)];
    await chooseMore(tester, 'Refresh');
    expectNone(find.text('Or drop it'));
    expect(
      textIn(tester, find.byKey(const Key('thread reply t1'))).controller.text,
      isEmpty,
    );
  });

  testWidgets('a Viewed tick stays when the marks cannot be read again or were '
      'read before it', (tester) async {
    final (state, git) = await pumpTab(
      tester,
      detail: pullRequestDetailOf(viewedFiles: 'host'),
    );
    final late = git.gates['pullRequestViewed'] = Completer<void>();
    await chooseMore(tester, 'Refresh');
    await tap(tester, find.byKey(const Key('viewed src/a.rs')));
    late.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('1 / 1 viewed'));
    git.failures['pullRequestViewed'] = StateError('offline');
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('1 / 1 viewed'));
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(startsWith('Could not load which files you viewed.')),
    );
    git.viewed = const [BridgeFileViewed(key: 'src/a.rs', state: 'dismissed')];
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('0 / 1 viewed'));
  });

  testWidgets('a refresh that cannot read the files keeps the diff and the '
      'comment being typed', (tester) async {
    final (state, git) = await pumpTab(tester, detail: pullRequestDetailOf());
    await tester.tap(find.bySemanticsLabel('Comment on line 2'));
    await tester.pumpAndSettle();
    await typeInto(
      tester,
      find.byKey(const Key('diff-comment-field')),
      'Rename it here',
    );
    git.failures['pullRequestFiles'] = StateError('offline');
    await chooseMore(tester, 'Refresh');
    expectOne(find.text('Rename it here'));
    expect(
      state.notices.value.map((notice) => notice.text),
      contains(startsWith('Could not load the changed files.')),
    );
  });

  testWidgets('a range of lines stays within one hunk of one file', (
    tester,
  ) async {
    final git = await pump(
      tester,
      files: [
        pullFileOf(
          'src/a.rs',
          '@@ -0,0 +1,2 @@\n+one\n+two\n@@ -9,0 +20 @@\n+twenty\n',
        ),
        pullFileOf('src/b.rs', '@@ -0,0 +30 @@\n+thirty\n'),
      ],
    );
    Future<void> comment(int line, String? extendTo, String text) async {
      await tester.tap(find.bySemanticsLabel('Comment on line $line'));
      await tester.pumpAndSettle();
      if (extendTo != null) {
        await tester.sendKeyDownEvent(.shiftLeft);
        await tester.tap(find.bySemanticsLabel('Comment on line $extendTo'));
        await tester.sendKeyUpEvent(.shiftLeft);
        await tester.pumpAndSettle();
      }
      await typeInto(tester, find.byKey(const Key('diff-comment-field')), text);
      await tap(tester, find.text('Add to review'));
    }

    await comment(1, '2', 'Both');
    await comment(1, '20', 'Only the last');
    await comment(20, '30', 'Only the other file');
    await tap(tester, find.text('Submit review (3)'));
    final [both, last, other] = git.reviewed.single;
    expect((both.start?.newLine, both.position.newLine), (1, 2));
    expect((last.start, last.position.newLine), (null, 20));
    expect((other.start, other.position.newLine), (null, 30));
  });

  testWidgets('what is typed while a reply is being sent stays', (
    tester,
  ) async {
    final git = await pump(
      tester,
      files: [aFile],
      threads: [threadOf('t1', path: 'src/a.rs', line: 2)],
    );
    final reply = find.byKey(const Key('thread reply t1'));
    final sending = git.gates['replyToPullRequestThread'] = Completer<void>();
    await typeInto(tester, reply, 'Done');
    await tap(tester, sendReply);
    await tester.enterText(reply, 'One more thing');
    sending.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('One more thing'));
  });

  testWidgets('what is typed while a comment is being sent stays', (
    tester,
  ) async {
    final git = await pump(tester);
    final composer = find.byKey(const Key('pull request composer'));
    final sending = git.gates['commentOnPullRequest'] = Completer<void>();
    await typeInto(tester, composer, 'Looks good');
    await tap(tester, find.text('Send'));
    await tester.enterText(composer, 'One more thing');
    sending.complete();
    await tester.pumpAndSettle();
    expect(git.calls, contains('pr 7 comment Looks good'));
    expectOne(find.text('One more thing'));
    await tap(tester, find.text('Send'));
    expectNone(find.text('One more thing'));
  });

  testWidgets('a pending line comment and a reply being typed stay with the '
      'host they were written on', (tester) async {
    FakeGit checkout() => FakeGit(status: gitStatusOf(pullRequest: _pr))
      ..detail = pullRequestDetailOf()
      ..changedFiles = [aFile]
      ..threads = [threadOf('t1', path: 'src/a.rs', line: 2)];
    final here = FakeAgentHost()..session.gitBackend = checkout();
    final there = FakeAgentHost()
      ..environment = 'env-remote'
      ..session.gitBackend = checkout();
    final state = SessionState(here);
    addTearDown(state.dispose);
    await state.addHost('remote', there);
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Scaffold(
        body: ListenableBuilder(
          listenable: state.current,
          builder: (context, _) => PullRequestTab(state: state),
        ),
      ),
      size: const Size(800, 900),
    );
    await writeComment(tester, 'Drop it');
    await typeInto(tester, find.byKey(const Key('thread reply t1')), 'Done');
    expectOne(find.text('Submit review (1)'));

    await state.openThread('thread-1', address: 'remote', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(find.text('Done'));
    expectNone(find.text('Submit review (1)'));
    await typeInto(
      tester,
      find.byKey(const Key('pull request composer')),
      'Fine',
    );
    await tap(tester, find.text('Send'));
    expect(there.session.gitBackend.calls, ['pr 7 comment Fine']);
    expect(there.session.gitBackend.reviewed, isEmpty);

    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    expectOne(find.text('Done'));
    expectOne(find.text('Submit review (1)'));
  });

  test('a pull request merges by its own pick, then its project’s default, '
      'then the method last picked on this device, then the first allowed', () {
    const all = ['merge', 'squash', 'rebase'];
    BridgePullRequestDetail pull(
      int number, {
      String? byDefault,
      List<String> allowed = all,
    }) => pullRequestDetailOf(
      number: number,
      mergeMethods: allowed,
      defaultMergeMethod: byDefault,
    );
    final settings = ChatSettingsController();
    final picks = MergeMethodPicks()..kept = settings;
    expect(picks.of(pull(1)), 'merge');
    picks.pick(pull(1).url, 'rebase');
    expect(picks.of(pull(1, byDefault: 'squash')), 'rebase');
    expect(picks.of(pull(2, byDefault: 'squash')), 'squash');
    expect(picks.of(pull(2)), 'rebase');
    expect(picks.of(pull(2, allowed: ['merge', 'squash'])), 'merge');
    final later = MergeMethodPicks()
      ..kept = ChatSettingsController(.fromJson(settings.value.toJson()));
    expect(later.of(pull(3)), 'rebase');
  });

  testWidgets('a merge armed on one checkout is not armed on the next one that '
      'already shows the same pull request', (tester) async {
    BridgePullRequestDetail mergeable() =>
        pullRequestDetailOf(actions: const ['merge']);
    final (state, git) = await pumpTab(tester, detail: mergeable());
    final other = FakeGit(status: gitStatusOf(pullRequest: _pr))
      ..detail = mergeable();
    final next = GitState(other, onError: (_, _) {});
    void loaded() {}
    next.pullRequest.addListener(loaded);
    await tester.pumpAndSettle();
    expect(next.pullRequest.value, isNotNull);

    await tap(tester, find.text('Squash and merge'));
    expectOne(find.text('Confirm merge?'));
    final before = state.thread.git.value;
    state.thread.git.value = next;
    before.dispose();
    await tester.pumpAndSettle();
    next.pullRequest.removeListener(loaded);
    await tap(tester, find.text('Squash and merge'));
    expect([...git.calls, ...other.calls], isEmpty);
    expectOne(find.text('Confirm merge?'));
    await tester.pump(closeConfirmWindow);
  });
}
