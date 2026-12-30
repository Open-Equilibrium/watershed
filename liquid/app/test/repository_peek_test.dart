import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart' show PullRequestView;
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/system_open.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/source_place.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_issues_test.dart' show detailOf, issueOf;
import 'messages_kit.dart' show pickIn;
import 'repository_kit.dart';

const _root = '/work/watershed';

final _peek = find.byKey(const Key('repository peek'));

Finder _peekHeader(String text) =>
    inside(find.byKey(const Key('peek header')), find.text(text));

Future<void> _hover(WidgetTester tester, String title) async {
  final mouse = await tester.createGesture(kind: .mouse);
  addTearDown(mouse.removePointer);
  await mouse.addPointer(location: .zero);
  await mouse.moveTo(tester.getCenter(find.text(title)));
  await tester.pumpAndSettle();
}

String? get _focusLabel => FocusManager.instance.primaryFocus?.debugLabel;

void main() {
  late FakeGit git;
  late FakeGit hostGit;
  late FakeReads reads;
  late SessionState session;
  late CoreRepository core;
  late WorkspaceState workspace;
  final opened = <String>[];

  setUp(() {
    git = FakeGit()
      ..listed = [
        prOf(212, 'Fix login timeout'),
        prOf(218, 'Rate limit headers'),
      ];
    hostGit = FakeGit();
    reads = FakeReads(git);
    opened.clear();
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    runOpener = (program, arguments) async {
      opened.add(arguments.single);
      return ProcessResult(0, 0, '', '');
    };
  });

  tearDown(() => runOpener = Process.run);

  Future<void> pump(
    WidgetTester tester, {
    BridgeSourceList list = .pullRequests,
    List<BridgeSourceTab>? tabs,
    RepositoryRow? peek,
    String? readThrough,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    core = CoreRepository(tabs: tabs, readThrough: readThrough);
    workspace = WorkspaceState(core.bridge);
    addTearDown(workspace.dispose);
    session = SessionState(
      FakeAgentHost(git: hostGit)..environment = reads.threadsEnvironment!,
    )..chooseStartRoot(null);
    addTearDown(session.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: RepositoryListPage(
          open: core.page(list: list, peek: peek),
          place: () => SourcePlace(
            state: workspace,
            open: core.page(list: list, peek: peek),
            session: session,
            reads: reads,
            onChangeRepository: () {},
            onRemoveSource: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('columns leave before the title gets too narrow', (tester) async {
    await pump(tester);
    await tester.binding.setSurfaceSize(const Size(1100, 900));
    await tester.pumpAndSettle();
    final title = tester.getTopLeft(find.text('Title')).dx;
    final number = tester.getTopLeft(find.text('#')).dx;
    expect(number - title, greaterThanOrEqualTo(240));
  });

  testWidgets('a click opens the pull request beside the list, which keeps '
      'Title, # and the sorted column', (tester) async {
    await pump(tester);
    await tap(tester, find.text('Fix login timeout'));
    expectOne(_peek);
    expect(_peekHeader('#212'), findsOne);
    final list = find.byKey(const Key('repository list'));
    expect(inside(list, find.text('Title')), findsOne);
    expect(inside(list, find.text('#')), findsOne);
    expect(inside(list, find.text('Updated')), findsOne);
    expectNone(inside(list, find.text('Review')));
    expectNone(inside(list, find.text('Checks')));
    final view = tester.state(find.byType(PullRequestView));
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    expect(tester.state(find.byType(PullRequestView)), same(view));
    git.failures['pullRequest'] = StateError('GitHub is down');
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    expect(session.notices.value.last.text, contains('GitHub is down'));
    final read = git.calls.length;
    await pickIn(tester, 'columns', ['Checks']);
    expect(git.calls.skip(read).where((c) => c.startsWith('list')), isEmpty);
  });

  testWidgets('a list opened for a row shows it in the peek, which stays '
      'closed when the sidebar refreshes the list', (tester) async {
    await pump(
      tester,
      peek: PullRequestRow(
        prOf(218, 'Rate limit headers'),
        environment: 'env-mac',
      ),
    );
    expect(_peekHeader('#218'), findsOne);
    await tap(tester, find.byTooltip('Close'));
    workspace.reread(core.source);
    await tester.pumpAndSettle();
    expectNone(_peek);
  });

  for (final (from, open) in [
    (
      'a row menu',
      (WidgetTester tester) async {
        await _hover(tester, 'Rate limit headers');
        await tap(tester, rowMenuOf(218));
        await tap(tester, find.text('Fix findings'));
      },
    ),
    (
      'the peek',
      (WidgetTester tester) async {
        await tap(tester, find.text('Rate limit headers'));
        await tap(tester, find.byKey(const Key('pull request menu')));
        await tap(tester, find.text('Fix findings in a thread'));
      },
    ),
  ]) {
    testWidgets('Fix findings from $from starts the thread on the host the '
        'Source is read through', (tester) async {
      git
        ..listed = [prOf(218, 'Rate limit headers', checksState: 'failing')]
        ..detail = pullRequestDetailOf(
          number: 218,
          checks: const [PullRequestCheck(name: 'lint', status: 'failure')],
        );
      await pump(tester, readThrough: 'env-build');
      await session.loadStart();
      await session.openThread('thread-1', root: _root);
      await tester.pumpAndSettle();
      expect(session.thread.session, isNotNull);
      await open(tester);
      expect(git.calls, contains('pr worktree ${git.detail!.url}'));
      expect(
        (session.thread.startAddress, session.thread.startRoot.value),
        ('env-build', _root),
      );
    });
  }

  testWidgets('an open row menu stays with its row when another repository’s '
      'row with the same number takes its place', (tester) async {
    PullRequestSummary seventh(String repository) =>
        prOf(7, repository, repository: 'acme/$repository');
    git.listed = [seventh('api'), seventh('web')];
    await pump(tester);
    await tester.binding.setSurfaceSize(const Size(400, 900));
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('More').first);
    git.listed = [seventh('web'), seventh('api')];
    workspace.reread(core.source);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Open in browser'));
    expect(opened, ['https://github.com/acme/api/pull/7']);
  });

  testWidgets('a prompt from a row menu goes to the thread it was asked in, '
      'although another one was opened meanwhile', (tester) async {
    await pump(tester);
    await session.loadStart();
    await session.openThread('thread-1', root: _root);
    await tester.pumpAndSettle();
    final gate = git.gates['pullRequest'] = Completer<void>();
    await _hover(tester, 'Fix login timeout');
    await tap(tester, rowMenuOf(212));
    await tap(tester, find.text('Explain this PR'));

    await session.openThread('thread-2', root: _root);
    gate.complete();
    await tester.pumpAndSettle();
    final drafts = session.composerDrafts;
    expect(drafts.composer.text, isEmpty);
    expect(session.thread.diff.comments.value, isEmpty);
    expect(
      session.notices.value.last.text,
      'Added to the composer of the thread you asked from',
    );

    await session.openThread('thread-1', root: _root);
    await tester.pumpAndSettle();
    expect(drafts.composer.text, 'Explain this pull request.');
    expect(session.thread.diff.comments.value, hasLength(1));
  });

  testWidgets(
    '↓ and ↑ move the peek between rows through the same checkout, and '
    'focus stays on the row',
    (tester) async {
      await pump(tester);
      await tap(tester, find.text('Fix login timeout'));
      final checked = reads.checkedAt.length;
      await key(tester, .arrowDown);
      expect(_peekHeader('#218'), findsOne);
      expect(_focusLabel, 'repository grid');
      await key(tester, .arrowUp);
      expect(_peekHeader('#212'), findsOne);
      expect(reads.checkedAt, hasLength(checked));

      await key(tester, .escape);
      expectNone(_peek);
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expect(_peekHeader('#218'), findsOne);
      await key(tester, .f6);
      await key(tester, .tab);
      await key(tester, .escape);
      expectNone(_peek);
      final focused = FocusManager.instance.primaryFocus!.context!;
      expect(Actions.maybeFind<SwitchPartIntent>(focused), isNull);
    },
  );

  testWidgets('a comment typed in the peek gets ⏎, the arrows and esc', (
    tester,
  ) async {
    final csv = issueOf(number: 97, title: 'CSV export breaks on commas');
    git
      ..issueListing = issuesOf([csv])
      ..issueDetails['97'] = detailOf(summary: csv);
    await pump(tester, list: .issues, tabs: [sourceTabOf(.issues, 'All')]);
    await tap(tester, find.text('CSV export breaks on commas'));
    final field = find.byKey(const Key('issue comment'));
    await tester.ensureVisible(field);
    await typeInto(tester, field, 'one\ntwo');
    final typed = tester.widget<TextField>(field).controller!;
    expect(await tester.sendKeyEvent(.enter), isFalse);
    await key(tester, .arrowUp);
    expect(typed.selection.extentOffset, lessThan(4));
    await key(tester, .arrowDown);
    expect(typed.selection.extentOffset, greaterThan(3));
    await key(tester, .escape);
    expect(_peek, findsOne);
    expect(typed.text, 'one\ntwo');
  });

  testWidgets(
    'an open row: F6 goes to the peek and back, ⌘⏎ opens GitHub, Expand hides the list',
    (tester) async {
      await pump(tester);
      await tap(tester, find.text('Fix login timeout'));
      await key(tester, .f6);
      expect(_focusLabel, 'repository peek');
      await key(tester, .f6);
      expect(_focusLabel, 'repository grid');

      await tester.sendKeyDownEvent(.metaLeft);
      await key(tester, .enter);
      await tap(tester, find.text('Rate limit headers'));
      await tester.sendKeyUpEvent(.metaLeft);
      expect(opened, [
        'https://github.com/Open-Equilibrium/watershed/pull/212',
        'https://github.com/Open-Equilibrium/watershed/pull/218',
      ]);

      await tap(tester, find.byTooltip('Expand'));
      expectNone(find.byKey(const Key('repository list')));
      expectOne(_peek);
    },
  );

  testWidgets('⏎ on a branch opens its pull request; a branch without one '
      'opens its menu', (tester) async {
    git.remoteBranchList = [
      const BridgeRemoteBranch(
        name: 'main',
        shown: 'main',
        remote: 'origin',
        default_: true,
      ),
      BridgeRemoteBranch(
        name: 'feat/rate-limit-headers',
        shown: 'feat/rate-limit-headers',
        remote: 'origin',
        default_: false,
        pullRequest: prOf(218, 'Rate limit headers'),
      ),
    ];
    await pump(tester, list: .branches, tabs: [sourceTabOf(.branches, 'All')]);
    await tap(tester, find.text('feat/rate-limit-headers'));
    expect(_peekHeader('#218'), findsOne);
    await tap(tester, find.text('main').first);
    await tap(tester, find.text('Start thread on this branch'));
    expect(session.thread.base.value, 'origin/main');
  });

  testWidgets('Start thread on an issue attaches the issue', (tester) async {
    final csv = issueOf(number: 97, title: 'CSV export breaks on commas');
    git.issueListing = issuesOf([csv]);
    hostGit.issueDetails['97'] = detailOf(summary: csv);
    await pump(tester, list: .issues, tabs: [sourceTabOf(.issues, 'All')]);
    await _hover(tester, 'CSV export breaks on commas');
    await tap(tester, rowMenuOf(97));
    await tap(tester, find.text('Start thread from this issue'));
    expect(session.thread.issue.value?.detail.summary.reference.key, '97');
  });

  testWidgets('Checkout… on a pull request uses the reading host’s checkout', (
    tester,
  ) async {
    await pump(tester);
    await _hover(tester, 'Fix login timeout');
    await tap(tester, rowMenuOf(212));
    await tap(tester, find.text('Fix findings'));
    expectOne(find.text('Fix findings'));
    await tester.tap(find.text('Checkout…'));
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Local'));
    expect(
      git.calls,
      contains(
        'check out https://github.com/Open-Equilibrium/watershed/pull/212 '
        'worktree=false',
      ),
    );
    expect(
      hostGit.calls.where((call) => call.startsWith('check out')),
      isEmpty,
    );
  });
}
