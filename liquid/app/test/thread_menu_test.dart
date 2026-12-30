import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _scratch = '/Users/ann/.meta-harness/t3/scratch';

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, BridgeThreadSummary thread) =>
      showChat(
        tester,
        root: acmeRoot,
        size: const Size(1600, 1200),
        transcript: [chatItem(item(1, .userMessage), 1, 'the login fails')],
        threads: [thread],
        prepare: (host) => host.threadRoots = {'thread-1': acmeRoot},
      );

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
    final chat = await showChat(
      tester,
      root: _scratch,
      size: const Size(1600, 1200),
      threads: [
        threadOf('thread-1', title: 'Sketch', worktree: '$_scratch/2026-03-02'),
      ],
      prepare: (host) => host.threadRoots = {'thread-1': _scratch},
    );
    await chat.choose('Sketch', ['Organize', 'Turn into project']);
    expect(chat.host.calls, contains('turnIntoProject thread-1'));
  });

  testWidgets('the header menu stops auto-settling and starts a thread in the '
      'same worktree', (tester) async {
    final chat = await showChat(
      tester,
      size: const Size(1600, 1200),
      threads: [
        threadOf(
          'thread-1',
          title: 'Fix login',
          branch: 'fix/login',
          worktree: '/work/trees/login',
        ),
      ],
    );
    final menu = find.byTooltip('Thread menu');
    await tap(tester, menu);
    await tap(tester, find.text('Auto-settle behavior'));
    await tap(tester, find.text('Never'));
    expect(chat.host.calls, contains('neverAutoSettle thread-1'));
    await tap(tester, menu);
    await tap(tester, find.text('New thread on fix/login'));
    expect(chat.state.thread.worktree.value, '/work/trees/login');
  });

  testWidgets('Find in thread of the header menu opens the search', (
    tester,
  ) async {
    await show(tester, threadOf('thread-1', title: 'Fix login'));
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Find in thread'));
    expectOne(find.byType(DocumentFind));
  });
}
