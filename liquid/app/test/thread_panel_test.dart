import 'dart:async';

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/issues_page.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/diff/diff_panel.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:flutter/material.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _noGit = gitStatusOf(repository: false);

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

  testWidgets('Initialize Git starts Git once in a project outside Git, and '
      'not while the thread runs', (tester) async {
    final chat = await showChat(tester);
    await chat.setGit(_noGit);
    final menu = find.byTooltip('Thread menu');
    final initialize = find.text('Initialize Git');
    chat.state.thread.status.value = RunStatus.running;
    await tester.pumpAndSettle();
    await tap(tester, menu);
    await tap(tester, initialize);
    expect(chat.git.calls, isNot(contains('init')));
    await tester.tapAt(Offset.zero);
    chat.state.thread.status.value = RunStatus.idle;
    await tester.pumpAndSettle();

    final started = chat.git.gates['init'] = Completer<void>();
    await tap(tester, menu);
    await tester.tap(initialize);
    await tester.pump();
    await tester.tap(menu);
    await tester.pump();
    expectOne(find.byTooltip('Initializing…'));
    started.complete();
    await tester.pumpAndSettle();
    expect(chat.git.calls, contains('init'));
  });

  testWidgets('a thread in no project, or in a Git repository, offers no '
      'Initialize Git', (tester) async {
    final chat = await showChat(
      tester,
      root: '/Users/ann/Library/Application Support/Liquid/Threads/2026-12-15 1200',
    );
    await chat.setGit(_noGit);
    await tap(tester, find.byTooltip('Thread menu'));
    expectNone(find.text('Initialize Git'));
    await showChat(tester);
    await tap(tester, find.byTooltip('Thread menu'));
    expectNone(find.text('Initialize Git'));
  });

  testWidgets('the permission menu of a running thread says when a change '
      'applies and that some providers must stop first', (tester) async {
    final chat = await showChat(tester);
    chat.state.thread.permissions.value = BridgePermissions.autoAcceptEdits;
    for (final status in [RunStatus.idle, RunStatus.running]) {
      chat.state.thread.status.value = status;
      await tester.pumpAndSettle();
      await tap(tester, find.text('Auto-accept edits'));
      expect(
        find
            .text(
              'Applies from your next message. '
              'Some providers need the turn stopped first.',
            )
            .evaluate()
            .isNotEmpty,
        status == RunStatus.running,
      );
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();
    }
  });

  testWidgets('the Pull request tab shows the thread’s pull request', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.setGit(
      gitStatusOf(
        pullRequest: const BridgeBranchPullRequest(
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

  testWidgets('outside Git the panel has no Diff or Pull request tab and an '
      'open Diff shows Files; back in Git they join after Files without '
      'moving the other tabs', (tester) async {
    final chat = await showChat(tester);
    Future<void> togglePanel() =>
        chat.press(LogicalKeyboardKey.keyB, option: true);
    await chat.press(LogicalKeyboardKey.keyD);
    expectOne(find.byType(DiffPanel));
    await chat.setGit(_noGit);
    expectNone(find.byType(DiffPanel));
    expectOne(find.byType(FilesPanel));
    await togglePanel();
    expectNone(find.byType(FilesPanel));
    await togglePanel();
    expectOne(find.byType(FilesPanel));
    for (final label in ['Diff', 'Pull request']) {
      expectNone(chat.tab(label));
    }
    await chat.press(LogicalKeyboardKey.keyD);
    expectNone(find.byType(DiffPanel));

    double left(String label) => tester.getTopLeft(chat.tab(label)).dx;
    const kept = ['Browser', 'Terminal', 'Files'];
    final before = [...kept.map(left)];
    await chat.setGit(gitStatusOf());
    expect([...kept.map(left)], before);
    expect(left('Diff'), greaterThan(left('Files')));
    expect(left('Pull request'), greaterThan(left('Diff')));
  });

  testWidgets('opening a side page closes the one shown before it, and Close '
      'or Escape leaves it', (tester) async {
    await showChat(tester, gitProjects: const [acmeGitLabProject]);
    final usage = find.byKey(const Key('sidebar usage'));
    await tap(tester, usage);
    expectOne(find.byType(UsagePage));
    await tap(tester, find.byKey(const Key('sidebar issues')));
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(IssuesPage));
    await tap(tester, find.byTooltip('Close'));
    expectNone(find.byType(IssuesPage));
    await tap(tester, usage);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(UsagePage));
    expectOne(find.byType(ChatView));
  });

  testWidgets('the Terminal tab follows the open thread: after a switch its '
      'terminals and their input belong to the new thread', (tester) async {
    runIdleTasksDuringAnimations(tester);
    final chat = await showTwoThreads(tester);
    final first = chat.session;
    await chat.openPanel('Terminal');
    expect(first.calls, contains('terminal open term-1 80x24'));

    final second = FakeSession(id: 'thread-2');
    await chat.pick('Add tests', second);
    await tap(tester, find.byKey(const Key('new terminal')));
    expect(second.calls, contains('terminal open term-1 80x24'));
    second.emitTerminal(
      'term-1',
      BridgeTerminalEvent(
        kind: BridgeTerminalKind.output,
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

    await tap(tester, find.byTooltip('Close Terminal'));
    expectOne(find.text('Close terminal “Terminal 1”?'));
    expect(second.calls, isNot(contains('terminal close term-1')));
  });
}
