import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_requests_page.dart';
import 'package:liquid/src/agent/workflows_page.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _pullRequest = BridgeBranchPullRequest(
  number: 7,
  title: 'Add a feature',
  url: 'https://github.com/o/r/pull/7',
  state: 'merged',
  draft: false,
  base: 'main',
);

void main() {
  Finder bar() => find.byKey(const Key('command center'));

  Finder inBar(String text) =>
      find.descendant(of: bar(), matching: find.text(text));

  Future<(SessionState, FakeAgentHost)> show(
    WidgetTester tester, {
    List<BridgeHostProject> gitProjects = const [acmeGitProject],
    BridgeGitStatus? status,
  }) async {
    final kit = PageKit();
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Plan')]
      ..gitProjectList = gitProjects;
    host.session.gitBackend.current = status ?? gitStatusOf();
    final session = SessionState(host);
    await session.loadStart();
    await session.openThread('thread-1', root: acmeRoot);
    await kit.show(
      tester,
      const [],
      fresh: true,
      session: session,
      before: () =>
          kit.fake.areas.add(const BridgeArea(id: 'a1', name: 'Home')),
    );
    await tester.pumpAndSettle();
    return (session, host);
  }

  Future<void> actions(WidgetTester tester, [String typed = '']) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      '>$typed',
    );
    await tester.pumpAndSettle();
  }

  testWidgets('without a Git project Do lists Workflows but not Pull '
      'requests or Issues', (tester) async {
    await show(tester, gitProjects: const []);
    await actions(tester);
    expectOne(inBar('Do'));
    expectNone(inBar('Pull requests'));
    expectNone(inBar('Issues'));
    await tap(tester, inBar('Workflows'));
    expectOne(find.byType(WorkflowsPage));
  });

  testWidgets('with only GitHub projects Do lists Workflows but not Pull '
      'requests or Issues', (tester) async {
    await show(tester, gitProjects: const [acmeGitProject]);
    await actions(tester);
    expectNone(inBar('Pull requests'));
    expectNone(inBar('Issues'));
    expectOne(inBar('Workflows'));
  });

  testWidgets('with a Git project outside GitHub Do opens the Pull requests '
      'page', (tester) async {
    await show(tester, gitProjects: const [acmeGitLabProject]);
    await actions(tester, 'pull');
    await tap(tester, inBar('Pull requests'));
    expectOne(find.byType(PullRequestsPage));
  });

  testWidgets('a Git thread with a pull request, even a merged one, offers it '
      'and Checkout pull request…', (tester) async {
    await show(tester, status: gitStatusOf(pullRequest: _pullRequest));
    await actions(tester, 'pull request');
    await tap(tester, inBar('Pull request of this thread'));
    expectOne(find.byType(PullRequestTab));

    await actions(tester, 'checkout');
    await tap(tester, inBar('Checkout pull request…'));
    expectOne(find.text('Checkout pull request'));
  });

  testWidgets('a thread outside Git offers neither its pull request nor '
      'Checkout pull request…', (tester) async {
    await show(tester, status: gitStatusOf(repository: false));
    await actions(tester, 'pull request');
    expectNone(inBar('Pull request of this thread'));
    expectNone(inBar('Checkout pull request…'));
  });

  testWidgets('Initialize Git starts Git in a project thread outside Git and '
      'is disabled while the thread runs', (tester) async {
    final (state, host) = await show(
      tester,
      status: gitStatusOf(repository: false),
    );
    state.thread.status.value = RunStatus.running;
    await actions(tester, 'git');
    await tap(tester, inBar('Initialize Git'));
    expect(host.session.gitBackend.calls, isNot(contains('init')));

    state.thread.status.value = RunStatus.idle;
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await actions(tester, 'git');
    await tap(tester, inBar('Initialize Git'));
    expect(host.session.gitBackend.calls, contains('init'));
  });

  testWidgets('Initialize Git is disabled with Initializing… while Git '
      'initializes', (tester) async {
    final (state, host) = await show(
      tester,
      status: gitStatusOf(repository: false),
    );
    final init = Completer<void>();
    host.session.gitBackend.gates['init'] = init;
    unawaited(state.thread.git.value.initialize());
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pump();
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      '>git',
    );
    await tester.pump();
    expectOne(find.byTooltip('Initializing…'));

    init.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('a Git thread offers no Initialize Git', (tester) async {
    await show(tester);
    await actions(tester, 'git');
    expectNone(inBar('Initialize Git'));
  });
}
