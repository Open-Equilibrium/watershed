import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:flutter/material.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  testWidgets('the thread menu of the header renames the thread', (
    tester,
  ) async {
    final chat = await showChat(tester);
    expectOne(chat.inHeader('acme-api'));
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Rename thread'));
    expectOne(find.byKey(const Key('rename field')));
  });

  testWidgets('Initialize Git waits until the thread stops running', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.setGit(gitStatusOf(repository: false));
    for (final status in RunStatus.values.reversed) {
      chat.state.thread.status.value = status;
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Thread menu'));
      await tap(tester, find.text('Initialize Git'));
      expect(chat.git.calls.contains('init'), status == .idle);
      await tester.tapAt(.zero);
      await tester.pumpAndSettle();
    }
  });

  testWidgets('a thread in no project, or in a Git repository, offers no '
      'Initialize Git', (tester) async {
    final chat = await showChat(
      tester,
      root: '/Users/ann/Library/Application Support/Liquid/Threads/2026-12-15 1200',
    );
    await chat.setGit(gitStatusOf(repository: false));
    await tap(tester, find.byTooltip('Thread menu'));
    expectNone(find.text('Initialize Git'));
    await showChat(tester);
    await tap(tester, find.byTooltip('Thread menu'));
    expectNone(find.text('Initialize Git'));
  });

  testWidgets('a restricted thread explains why the composer is blocked', (
    tester,
  ) async {
    final chat = await showChat(tester);
    chat.host.session.mode = .supervised;
    expect(await chat.state.thread.send('Go on'), isFalse);
    await tester.pumpAndSettle();
    expectOne(find.text('This thread can’t continue in Liquid'));
    expectNone(find.byKey(const Key('permissions')));
    expect(chat.host.session.calls, isNot(contains('send Go on')));
  });

  testWidgets('the Pull request tab shows the thread’s pull request', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.setGit(
      gitStatusOf(
        pullRequest: const BranchPullRequest(
          number: 7,
          title: 'Add a feature',
          url: 'https://github.com/o/r/pull/7',
          state: 'open',
          draft: false,
          base: 'main',
        ),
      ),
    );
    await chat.openPanel('Pull request');
    expectOne(find.byType(PullRequestTab));
    expectOne(find.text('Add a feature'));
  });

  testWidgets('opening a side page closes the one shown before it, and Close '
      'or Escape leaves it', (tester) async {
    await showChat(tester, gitProjects: const [acmeGitLabProject]);
    final usage = find.byKey(const Key('sidebar usage'));
    await tap(tester, usage);
    expectOne(find.byType(UsagePage));
    await tap(tester, find.byKey(const Key('sidebar issues')));
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(RepositoryListPage));
    await tap(tester, find.byTooltip('Close issues'));
    expectNone(find.byType(RepositoryListPage));
    await tap(tester, usage);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(ChatView));
  });

  testWidgets('each thread has its own panel: a new thread has none open, its '
      'terminals and their input are its own, and coming back attaches the '
      'first thread’s terminal again', (tester) async {
    runIdleTasksDuringAnimations(tester);
    final chat = await showTwoThreads(tester);
    final first = chat.session;
    await chat.openPanel('Terminal');
    expect(first.calls, contains('terminal open term-1 80x24'));

    final second = FakeSession(id: 'thread-2');
    await chat.pick('Add tests', second);
    expectNone(find.byKey(const Key('right panel')));
    await chat.openPanel('Terminal');
    expect(second.calls, contains('terminal open term-1 80x24'));
    second.emitTerminal(
      'term-1',
      BridgeTerminalEvent(
        kind: .output,
        text: '% ',
        status: '',
        hasRunningSubprocess: false,
      ),
    );
    await tester.pumpAndSettle();
    tester
        .widget<TerminalView>(find.byType(TerminalView))
        .controller
        .sendText('ls');
    await tester.pumpAndSettle();
    expect(second.calls, contains('terminal write term-1 "ls"'));
    expect(
      first.calls.where((call) => call.startsWith('terminal open')),
      hasLength(1),
    );
    expect(first.calls, isNot(contains(startsWith('terminal write'))));
    await chat.pick('Fix login', first);
    expectOne(find.byType(TerminalView));
    expect(
      first.calls.where((call) => call == 'terminal open term-1 80x24'),
      hasLength(greaterThan(1)),
    );
    await chat.openPanel('Diff');
    await chat.setGit(gitStatusOf(repository: false));
    expectNone(chat.tab('Diff'));
  });
}
