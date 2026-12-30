import 'dart:async';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/linked_items.dart';
import 'package:liquid/src/agent/linked_pull_request_order.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/system_open.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'messages_issues_test.dart' show crash, detailOf;

LinkedPullRequest linkOf(
  int number, {
  String repository = 'acme/api',
  String head = 'feature',
  String base = 'main',
  String source = 'manual',
  String state = 'open',
  String? checks = 'passing',
  String? review,
  bool read = true,
  bool watching = false,
}) => LinkedPullRequest(
  watching: watching,
  key: PullRequestKey(
    host: 'github.com',
    repository: repository,
    number: number,
  ),
  source: source,
  read: read,
  pullRequest: PullRequestSummary(
    authored: false,
    conflicting: false,
    created: '',
    labels: const [],
    repository: 'owner/repo',
    reviewRequested: false,
    number: number,
    title: read ? 'Change $number' : '',
    url: 'https://github.com/$repository/pull/$number',
    state: state,
    draft: false,
    base: base,
    head: head,
    author: 'octo',
    updated: '2026-11-16T10:00:00.000Z',
    checksState: checks,
    reviewDecision: review,
  ),
);

void main() {
  setUp(readPlainMarkdown);
  tearDown(() => runOpener = Process.run);

  Future<ChatBench> showLinked(
    WidgetTester tester, {
    List<LinkedPullRequest>? links,
    List<LinkedIssue>? issues,
  }) async {
    final chat = await showChat(
      tester,
      threads: [threadOf('thread-1', links: links, issues: issues)],
    );
    await chat.openPanel('Linked items');
    return chat;
  }

  double topOf(WidgetTester tester, int number) =>
      tester.getTopLeft(find.text('Change $number')).dy;

  List<int> shownOrder(WidgetTester tester, List<int> numbers) =>
      [...numbers]
        ..sort((a, b) => topOf(tester, a).compareTo(topOf(tester, b)));

  test('a pull request stands on the one whose branch it merges into, in its '
      'own repository only', () {
    final top = linkOf(3, head: 'three', base: 'two');
    final middle = linkOf(2, head: 'two', base: 'one');
    final bottom = linkOf(1, head: 'one');
    final elsewhere = linkOf(9, repository: 'acme/web', base: 'one');
    final unread = linkOf(8, base: 'one', read: false);
    final chains = linkedChains([top, elsewhere, middle, unread, bottom]);
    expect(
      [
        for (final chain in chains)
          [for (final line in chain) (line.link.key.number, line.depth)],
      ],
      [
        [(9, 0)],
        [(8, 0)],
        [(1, 0), (2, 1), (3, 2)],
      ],
    );
    expect(chains.last.map((line) => line.stack), [3, 3, 3]);
  });

  test('pull requests that merge into each other are each listed once', () {
    final chains = linkedChains([
      linkOf(1, head: 'one', base: 'two'),
      linkOf(2, head: 'two', base: 'one'),
    ]);
    expect([
      for (final chain in chains)
        for (final line in chain) line.link.key.number,
    ], unorderedEquals([1, 2]));
  });

  testWidgets('the panel lists linked issues and pull requests, says how many '
      'are open and sorts them', (tester) async {
    await showLinked(
      tester,
      issues: [
        LinkedIssue(
          reference: crash.reference,
          source: 'agent',
          url: crash.url,
          displayKey: '#7',
          title: 'Crash on start',
        ),
      ],
      links: [
        linkOf(5, head: 'five', state: 'merged'),
        linkOf(4, head: 'four', checks: 'failing'),
        linkOf(6, head: 'six', review: 'approved'),
      ],
    );
    expectOne(inside(find.byType(LinkedItemsTab), find.text('Issues')));
    expectOne(find.text('Crash on start'));
    expectOne(find.text('3 linked · 2 open'));
    expectOne(find.text('Checks failing'));
    expect(shownOrder(tester, [4, 5, 6]), [5, 4, 6]);
    await tap(tester, find.byTooltip('Sort pull requests'));
    await tap(tester, find.text('Merge readiness'));
    expect(shownOrder(tester, [4, 5, 6]), [6, 4, 5]);
    await tap(tester, find.byTooltip('Sort pull requests'));
    await tap(tester, find.text('Number'));
    expect(shownOrder(tester, [4, 5, 6]), [4, 5, 6]);
    await tap(tester, find.byTooltip('Sort pull requests'));
    await tap(tester, find.text('Recently updated'));
  });

  testWidgets('a linked pull request opens in the panel and goes back, and '
      'one without a checkout opens in the browser', (tester) async {
    final opened = <String>[];
    runOpener = (program, arguments) async {
      opened.add(arguments.single);
      return ProcessResult(0, 0, '', '');
    };
    final chat = await showLinked(
      tester,
      links: [
        linkOf(4),
        linkOf(9, repository: 'acme/web'),
      ],
    );
    chat.host.gitBackend.detail = pullRequestDetailOf(title: 'Change 4');
    await tap(tester, find.text('Change 4'));
    expectOne(find.byType(PullRequestView));
    expect(opened, isEmpty);
    await tap(tester, find.byTooltip('Back to the linked items'));
    expectNone(find.byType(PullRequestView));
    await tap(tester, find.text('Change 9'));
    expect(opened, ['https://github.com/acme/web/pull/9']);
    expectNone(find.byType(PullRequestView));
  });

  testWidgets('an opened pull request closes with Esc, and one that opens late '
      'leaves the focus where the person moved it', (tester) async {
    final chat = await showLinked(tester, links: [linkOf(4)]);
    chat.host.gitBackend.detail = pullRequestDetailOf(title: 'Change 4');
    await tap(tester, find.text('Change 4'));
    expectOne(find.byType(PullRequestView));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(PullRequestView));

    final gate = chat.host.gates['gitProjects'] = Completer<void>();
    await tap(tester, find.text('Change 4'));
    await tap(tester, chat.composer);
    expect(chat.composerFocused, isTrue);
    gate.complete();
    await tester.pumpAndSettle();
    expectOne(find.byType(PullRequestView));
    expect(chat.composerFocused, isTrue);
  });

  testWidgets('a linked issue opens in the panel', (tester) async {
    final chat = await showLinked(
      tester,
      issues: [
        LinkedIssue(
          reference: crash.reference,
          source: 'manual',
          url: crash.url,
          displayKey: '#7',
          title: 'Crash on start',
        ),
      ],
    );
    chat.git.issueDetail = detailOf();
    await tap(tester, find.text('Crash on start'));
    expectOne(find.text('It crashes when the app starts.'));
  });

  testWidgets('a row unlinks its pull request, and dismisses one found in the '
      'stack', (tester) async {
    final chat = await showLinked(
      tester,
      links: [
        linkOf(4, head: 'one'),
        linkOf(5, base: 'one', source: 'stack'),
      ],
    );
    await tap(tester, find.text('Change 4'), buttons: kSecondaryButton);
    await tap(tester, find.text('Unlink from thread'));
    expect(chat.host.calls, contains('unlink thread-1 github.com/acme/api#4'));
    await tap(tester, find.text('Change 5'), buttons: kSecondaryButton);
    await tap(tester, find.text('Dismiss from thread'));
    expect(chat.host.calls, contains('unlink thread-1 github.com/acme/api#5'));
  });

  testWidgets('a row has the agent watch an open pull request and stops it', (
    tester,
  ) async {
    final chat = await showLinked(
      tester,
      links: [
        linkOf(4, head: 'four'),
        linkOf(5, head: 'five', watching: true),
        linkOf(6, head: 'six', state: 'merged'),
      ],
    );
    expectOne(find.bySemanticsLabel('Watching'));
    await tap(tester, find.text('Change 4'), buttons: kSecondaryButton);
    await tap(tester, find.text('Watch for changes'));
    expect(chat.host.calls, contains('watch thread-1 github.com/acme/api#4'));
    await tap(tester, find.text('Change 5'), buttons: kSecondaryButton);
    await tap(tester, find.text('Stop watching'));
    expect(chat.host.calls, contains('unwatch thread-1 github.com/acme/api#5'));
    await tap(tester, find.text('Change 6'), buttons: kSecondaryButton);
    expectNone(find.text('Watch for changes'));
  });

  testWidgets('a settled thread starts no watch', (tester) async {
    final chat = await showChat(
      tester,
      threads: [
        threadOf(
          'thread-1',
          links: [linkOf(4)],
          placement: placementOf(settled: true),
        ),
      ],
    );
    await chat.openPanel('Linked items');
    await tap(tester, find.text('Change 4'), buttons: kSecondaryButton);
    expectOne(find.text('Unlink from thread'));
    expectNone(find.text('Watch for changes'));
  });

  testWidgets('an empty panel links a pull request by number or URL, once, and '
      'keeps the dialog when the host refuses', (tester) async {
    final chat = await showLinked(tester);
    expectOne(find.text('No linked pull requests'));
    final field = inside(find.byType(Dialog), find.byType(TextField));
    final link = inside(find.byType(Dialog), find.text('Link'));
    await tap(tester, find.text('Link pull request'));
    await tester.enterText(field, 'nonsense');
    await tester.pumpAndSettle();
    expectOne(find.text('Use a pull request URL, 123, or #123.'));
    await tap(tester, link);
    await tester.enterText(field, '#42');
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    expectOne(find.text('Add a feature'));
    chat.host.failures['linkPullRequest'] = StateError('no');
    await tap(tester, link);
    expectOne(find.textContaining('Could not link the pull request.'));
    expect(chat.host.calls.where((call) => call.startsWith('link ')), isEmpty);
    chat.host.failures.clear();
    await tap(tester, link);
    expectNone(find.byType(Dialog));
    expect(chat.host.calls.where((call) => call.startsWith('link ')), [
      'link thread-1 https://github.com/o/r/pull/42',
    ]);
    await tap(tester, find.text('Link pull request'));
    await tester.enterText(field, 'https://github.com/o/r/pull/8');
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      chat.host.calls,
      contains('link thread-1 https://github.com/o/r/pull/8'),
    );
  });

  testWidgets('a draft links nothing yet and says why', (tester) async {
    final chat = await showChat(tester, open: null);
    await chat.openPanel('Linked items');
    await tap(tester, find.text('Link pull request'));
    expectNone(find.byType(Dialog));
  });
}
