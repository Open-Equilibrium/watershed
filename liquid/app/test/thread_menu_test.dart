import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/settings/projects_pane.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _scratch = '/Users/ann/.meta-harness/t3/scratch';

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester,
    BridgeThreadSummary thread, {
    String root = acmeRoot,
  }) => showChat(
    tester,
    root: root,
    size: const Size(1600, 1200),
    transcript: [
      chatItem(item(1, BridgeItemKind.userMessage), 1, 'the login fails'),
    ],
    threads: [thread],
    prepare: (host) => host.threadRoots = {'thread-1': root},
  );

  final menu = find.byTooltip('Thread menu');

  testWidgets('the header menu offers what the thread’s own menu does', (
    tester,
  ) async {
    final chat = await show(
      tester,
      threadOf('thread-1', title: 'Fix login', branch: 'fix/login'),
    );
    await tap(tester, menu);
    for (final entry in [
      'Find in thread',
      'New thread on fix/login',
      'Pin thread',
      'Settle thread',
      'Snooze',
      'Rename thread',
      'Regenerate title',
      'Move to project…',
      'Continue on another agent host…',
      'Auto-settle behavior',
      'Copy link',
      'Copy other',
      'Project settings',
      'Archive thread',
      'Delete…',
    ]) {
      expectOne(find.text(entry));
    }
    expectNone(find.text('Turn into project'));

    await tap(tester, find.text('Pin thread'));
    expect(chat.host.calls, contains('pin thread-1'));

    await tap(tester, menu);
    await tap(tester, find.text('Find in thread'));
    expectOne(find.byType(DocumentFind));

    await tap(tester, menu);
    await tap(tester, find.text('Project settings'));
    expectOne(find.byType(ProjectsPane));
  });

  testWidgets('Auto-settle behavior turns settling off and on for one thread', (
    tester,
  ) async {
    final chat = await show(tester, threadOf('thread-1', title: 'Fix login'));
    await tap(tester, menu);
    await tap(tester, find.text('Auto-settle behavior'));
    await tap(tester, find.text('Never'));
    expect(chat.host.calls, contains('neverAutoSettle thread-1'));

    chat.host.failures['changeThread'] = StateError('no');
    await tap(tester, menu);
    await tap(tester, find.text('Auto-settle behavior'));
    await tap(tester, find.text('Follow settings'));
    expect(
      chat.state.notice.value!.text,
      startsWith('Could not update auto-settle'),
    );
  });

  testWidgets('New thread on a branch starts in the worktree of the thread', (
    tester,
  ) async {
    final chat = await show(
      tester,
      threadOf(
        'thread-1',
        title: 'Fix login',
        branch: 'fix/login',
        worktree: '/work/trees/login',
      ),
    );
    await tap(tester, menu);
    await tap(tester, find.text('New thread on fix/login'));
    expect(chat.state.thread.draft, isTrue);
    expect(chat.state.startRoot.value, acmeRoot);
    expect(chat.state.thread.worktree.value, '/work/trees/login');
    expect(chat.state.thread.newWorktree.value, isFalse);
    expectOne(find.text('Current worktree'));
  });

  testWidgets('the project in the header starts a new thread there', (
    tester,
  ) async {
    final chat = await show(tester, threadOf('thread-1', title: 'Fix login'));
    await tap(tester, find.byTooltip('New thread in acme-api'));
    expect(chat.state.thread.draft, isTrue);
    expect(chat.state.startRoot.value, acmeRoot);
    expectNone(find.byTooltip('New thread in acme-api'));
  });

  testWidgets('a thread without a project that has its own folder can become '
      'one', (tester) async {
    final chat = await show(
      tester,
      threadOf('thread-1', title: 'Sketch', worktree: '$_scratch/2026-03-02'),
      root: _scratch,
    );
    expectNone(find.byTooltip(RegExp('New thread in')));
    await chat.openMenu('Sketch');
    await tap(tester, find.text('Organize'));
    await tap(tester, find.text('Turn into project'));
    expect(chat.host.calls, contains('turnIntoProject thread-1'));
    expect(chat.state.notice.value!.text, 'Project created: Sketch');
  });
}
