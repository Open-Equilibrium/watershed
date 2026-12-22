import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/draft_rows.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell_menus.dart';
import 'package:liquid/src/agent/tabs/new_tab_page.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/diff/diff_view.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/conversation.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/repository_menus.dart';
import 'package:liquid/src/workspace/repository_rows.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'issues_page_test.dart' show detailOf, issueOf;
import 'page_kit.dart';
import 'repository_kit.dart';

final _issue = issueOf(number: 97, title: 'CSV export breaks on commas');
final _pull = prOf(212, 'Fix login timeout', checksState: 'failing');
const _branch = BridgeRemoteBranch(
  name: 'feature',
  shown: 'feature',
  remote: 'upstream',
  default_: false,
);

void main() {
  final kit = PageKit();
  late FakeAgentHost host;
  late SessionState session;

  Finder tabs() => find.descendant(
    of: find.byType(TabStrip),
    matching: find.byWidgetPredicate(
      (widget) =>
          widget is Semantics && widget.properties.role == SemanticsRole.tab,
    ),
  );

  Finder tab(String title) =>
      find.descendant(of: find.byType(TabStrip), matching: find.text(title));

  Finder row(String title) => find
      .descendant(of: find.byType(InkWell), matching: find.text(title))
      .first;

  List<String> bar(WidgetTester tester) => [
    for (final widget in tester.widgetList<Semantics>(tabs()))
      widget.properties.selected!
          ? '[${widget.properties.label}]'
          : widget.properties.label!,
  ];

  Future<void> page(WidgetTester tester, String title) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.createPage,
        area: kit.workspace.areas.value.first.id,
        text: title,
        id: 'page-$title',
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> show(
    WidgetTester tester, [
    List<String> pages = const [],
    List<BridgeAgent> agents = const [],
  ]) async {
    host = FakeAgentHost()
      ..agentList = agents
      ..threadList = [
        threadOf('thread-1', title: 'Fix login', updatedMs: 2),
        threadOf('thread-2', title: 'Add tests', updatedMs: 1),
      ];
    for (final thread in host.threadList) {
      host.sessions[thread.id] = FakeSession()..sessionTitle = thread.title;
    }
    session = SessionState(host);
    addTearDown(session.dispose);
    await tester.pump();
    await session.loadStart();
    await kit.show(tester, const [], session: session);
    for (final title in pages) {
      await page(tester, title);
    }
    if (pages.isNotEmpty) await tap(tester, row(pages.first));
  }

  Future<FakeGit> showSource(WidgetTester tester) async {
    final git = FakeGit()..issueDetails['97'] = detailOf(summary: _issue);
    host = FakeAgentHost(git: git)
      ..environment = 'env-mac'
      ..threadList = [threadOf('thread-1', title: 'Fix login')];
    host.threadRoots['thread-1'] = '/work/watershed';
    host.sessions['thread-1'] = FakeSession()..sessionTitle = 'Fix login';
    session = SessionState(host);
    addTearDown(session.dispose);
    await tester.pump();
    await kit.show(
      tester,
      const [],
      session: session,
      before: () => kit.fake
        ..areas.add(const BridgeArea(id: repositoryArea, name: 'Library'))
        ..pages[repositoryArea] = []
        ..sourceList[repositoryArea] = const [watershedSource],
    );
    return git;
  }

  Future<String> openSource(WidgetTester tester) async {
    kit.workspace.open.value = const OpenPage.repository(
      repositoryArea,
      repositorySource,
      BridgeSourceList.issues,
    );
    await tester.pumpAndSettle();
    return bar(tester).single.replaceAll(RegExp(r'[\[\]]'), '');
  }

  Future<void> choose(
    WidgetTester tester,
    FakeGit git,
    RepositoryRow row,
    String label,
  ) async {
    RepositoryActions(
          state: session,
          reads: FakeReads(git),
          repository: watershedRepository,
          environment: 'env-mac',
        )
        .entries(tester.element(find.byType(TabStrip)), row, (run) => run())
        .whereType<MenuRow>()
        .firstWhere((entry) => entry.label == label)
        .onTap!();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
  }

  Future<void> commandTap(WidgetTester tester, Finder at) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.tap(at);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> press(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    List<LogicalKeyboardKey> held = const [LogicalKeyboardKey.metaLeft],
  }) async {
    for (final key in held) {
      await tester.sendKeyDownEvent(key);
    }
    await tester.sendKeyEvent(key);
    for (final key in held.reversed) {
      await tester.sendKeyUpEvent(key);
    }
    await tester.pumpAndSettle();
  }

  final composer = find.byKey(const Key('composer'));

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(composer, text);
    await tester.pumpAndSettle();
  }

  Future<void> ask(
    WidgetTester tester,
    String thread, {
    String on = fakeEnvironment,
  }) async {
    kit.fake
      ..agentGrants = [
        BridgeAgentGrant(
          host: on,
          thread: thread,
          profile: 'agent-scribe',
          state: BridgeGrantState.requested,
        ),
      ]
      ..announce(const BridgeResource(kind: BridgeResourceKind.workspace));
    await tester.pumpAndSettle();
    expect(
      session.notice.value?.text,
      'The agent wants to work in your Workspace',
    );
  }

  bool library(WidgetTester tester) =>
      tester.widget<Rail>(find.byType(Rail)).selected == RailItem.library;

  testWidgets('a plain click opens in the current tab; ⌘-click, a middle click '
      'and the menu open a tab of their own', (tester) async {
    await show(tester, ['Plan', 'Notes', 'Ideas', 'Later']);
    expect(bar(tester), ['[Plan]']);
    await tap(tester, row('Notes'));
    expect(bar(tester), ['[Notes]']);

    await commandTap(tester, row('Ideas'));
    expect(bar(tester), ['Notes', '[Ideas]']);
    await tap(tester, row('Plan'), buttons: kMiddleMouseButton);
    expect(bar(tester), ['Notes', 'Ideas', '[Plan]']);

    await tap(tester, row('Later'), buttons: kSecondaryButton);
    await tap(tester, find.text('Open in new tab'));
    expect(bar(tester), ['Notes', 'Ideas', 'Plan', '[Later]']);
    await tap(tester, row('Notes'));
    expect(bar(tester), ['[Notes]', 'Ideas', 'Plan', 'Later']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('threads and drafts open in the current tab or one of their own, '
      'and ⇧-click, then ⌘-click, selects threads without a tab', (
    tester,
  ) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await tap(tester, row('Fix login'));
    expect(bar(tester), ['[Fix login]']);
    await tap(tester, row('Add tests'), buttons: kMiddleMouseButton);
    expect(bar(tester), ['Fix login', '[Add tests]']);
    await press(tester, LogicalKeyboardKey.keyW);

    await tap(tester, row('Add tests'), buttons: kSecondaryButton);
    await tap(tester, find.text('Open in new tab'));
    expect(bar(tester), ['Fix login', '[Add tests]']);
    await press(tester, LogicalKeyboardKey.keyW);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(tester, row('Add tests'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await commandTap(tester, row('Fix login'));
    await commandTap(tester, row('Fix login'));
    expect(bar(tester), ['[Fix login]']);
    await tap(tester, row('Add tests'), buttons: kSecondaryButton);
    expectOne(find.text('Settle (2)'));
    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, row('Add tests'));
    expect(bar(tester), ['[Add tests]']);

    session.newSession(start: (address: null, root: acmeRoot));
    await tester.pumpAndSettle();
    await type(tester, 'Write the notes');
    await tap(tester, row('Fix login'));
    final draft = find.descendant(
      of: find.byType(DraftRows),
      matching: find.text('Write the notes'),
    );
    await commandTap(tester, draft);
    expect(bar(tester), ['Fix login', '[New thread]']);
    expect(session.composerDrafts.composer.text, 'Write the notes');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a found message opens its thread from a Page and jumps to the '
      'text; ⌘F and ⌘Z act on the tab that shows', (tester) async {
    await show(tester, ['Plan']);
    for (final thread in host.sessions.values) {
      thread.current = snapshotOf(
        transcript: [
          chatItem(item(1, BridgeItemKind.userMessage), 1, 'wait and retry'),
        ],
      );
    }
    host.matches = {
      'retry': const [
        BridgeThreadMatch(
          threadId: 'thread-2',
          snippet: 'wait and retry',
          fromPerson: true,
        ),
      ],
    };
    final found = find.byKey(const Key('document find field'));
    await press(tester, LogicalKeyboardKey.keyF);
    expectNone(found);

    await tap(tester, find.bySemanticsLabel('Messages'));
    expect(bar(tester), ['[Plan]']);
    await tap(tester, row('Fix login'), buttons: kSecondaryButton);
    await tap(tester, find.text('Settle thread'));
    await press(tester, LogicalKeyboardKey.keyZ);
    expect(host.calls, contains('undo settle thread-1'));
    expect(kit.fake.undos, 0);
    await tap(tester, row('Fix login'), buttons: kSecondaryButton);
    await tap(tester, find.text('Settle thread'));
    await key(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.keyZ);
    expect(kit.fake.undos, 1);

    await tester.enterText(find.byKey(const Key('thread-search')), 'retry');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    await commandTap(tester, find.byKey(const Key('session-thread-2')));
    expect(bar(tester), ['Plan', '[Add tests]']);
    expect(tester.widget<TextField>(found).controller?.text, 'retry');
    expectOne(find.text('1/1'));
    await tap(tester, find.byTooltip('Clear thread search'));
    await tap(tester, find.byKey(const Key('shelf-settled')));
    await tap(tester, row('Fix login'));
    expect(bar(tester), ['Plan', '[Fix login]']);
    expectNone(found);
    await press(tester, LogicalKeyboardKey.keyF);
    expect(tester.widget<TextField>(found).controller?.text, isEmpty);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('⌘Z takes back the newer of a thread action and a Page edit', (
    tester,
  ) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    Future<void> settle() async {
      await tap(tester, row('Fix login'), buttons: kSecondaryButton);
      await tap(tester, find.text('Settle thread'));
    }

    Future<void> edit(BridgeMutationKind kind) async {
      await kit.workspace.apply(
        mutation(kind, page: 'page-Plan', block: 'chat', text: 'Map'),
      );
      await tester.pumpAndSettle();
    }

    kit.fake.conversations['chat'] = const BridgeConversation(
      thread: BridgeConversationThread(
        environment: 'env-mac',
        thread: 'thread-2',
        title: 'Add tests',
      ),
    );
    await settle();
    await edit(BridgeMutationKind.followConversationTitle);
    await press(tester, LogicalKeyboardKey.keyZ);
    expect(host.calls, contains('undo settle thread-1'));
    expect(kit.fake.undos, 0);

    host.calls.clear();
    await settle();
    await edit(BridgeMutationKind.renamePage);
    await press(tester, LogicalKeyboardKey.keyZ);
    expect(host.calls, isNot(contains('undo settle thread-1')));
    expect(kit.fake.undos, 1);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('one list holds Pages and threads, and selecting a tab brings '
      'its sidebar and selection', (tester) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    expect(bar(tester), ['Plan', '[Fix login]']);
    expectOne(find.byType(ChatView));
    expect(session.thread.key.thread, 'thread-1');

    await tap(tester, tab('Plan'));
    expect((bar(tester).first, library(tester)), ('[Plan]', true));
    expectOne(find.byType(WorkspacePage));
    await tap(tester, tab('Fix login'));
    expect(library(tester), isFalse);
    expect(kit.workspace.open.value, isNull);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('＋ and ⌘T open a New tab, and what is opened there stays there', (
    tester,
  ) async {
    await show(tester, ['Plan']);
    await tap(tester, find.byKey(const Key('new tab')));
    expect(bar(tester), ['Plan', '[New tab]']);
    expectOne(find.byType(NewTabPage));
    await tap(
      tester,
      find.descendant(
        of: find.byType(NewTabPage),
        matching: find.text('Fix login'),
      ),
    );
    expect(bar(tester), ['Plan', '[Fix login]']);
    expectNone(find.byType(NewTabPage));

    await press(tester, LogicalKeyboardKey.keyT);
    expect(bar(tester), ['Plan', 'Fix login', '[New tab]']);
    await tap(
      tester,
      find.descendant(
        of: find.byType(NewTabPage),
        matching: find.text('New Page'),
      ),
    );
    expect(bar(tester), ['Plan', 'Fix login', '[New Page]']);
  });

  testWidgets('⌘W, a middle click and Close close a tab, ⌘⇧T reopens it, and '
      '⌘W closes the window only from a lone New tab', (tester) async {
    const channel = MethodChannel('liquid/window');
    final calls = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call.method);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await show(tester, ['Plan', 'Notes', 'Ideas']);
    await commandTap(tester, row('Notes'));
    await commandTap(tester, row('Ideas'));

    await press(tester, LogicalKeyboardKey.keyW);
    expect(bar(tester), ['Plan', '[Notes]']);
    await tap(tester, tab('Plan'), buttons: kMiddleMouseButton);
    expect(bar(tester), ['[Notes]']);
    await press(
      tester,
      LogicalKeyboardKey.keyT,
      held: [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.shiftLeft],
    );
    expect(bar(tester), ['[Plan]', 'Notes']);

    await tap(tester, find.bySemanticsLabel('Close Plan'));
    expect(bar(tester), ['[Notes]']);
    await press(tester, LogicalKeyboardKey.keyW);
    expect(bar(tester), ['[New tab]']);
    expect(calls, isEmpty);
    await press(tester, LogicalKeyboardKey.keyW);
    expect(calls, ['close']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('⌘W first closes what lies over the tab or holds the '
      'focus beside it', (tester) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));

    await press(tester, LogicalKeyboardKey.comma);
    expectOne(find.byType(SettingsPage));
    await press(tester, LogicalKeyboardKey.keyW);
    expectNone(find.byType(SettingsPage));
    await press(tester, LogicalKeyboardKey.keyK);
    expectOne(find.byType(CommandCenter));
    await press(tester, LogicalKeyboardKey.keyW);
    expectNone(find.byType(CommandCenter));
    await press(tester, LogicalKeyboardKey.keyD);
    expectOne(find.byType(DiffView));
    await press(tester, LogicalKeyboardKey.keyW);
    expectNone(find.byType(DiffView));
    expect(bar(tester), ['Plan', '[Fix login]']);

    await press(tester, LogicalKeyboardKey.keyD);
    await tap(tester, find.byKey(const Key('composer')));
    await press(tester, LogicalKeyboardKey.keyW);
    expect(bar(tester), ['[Plan]']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('⌘W from the menu bar leaves what is behind a dialog alone', (
    tester,
  ) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    void closeFromMenu() => tester
        .widget<AppMenuBar>(find.byType(AppMenuBar))
        .actions[Command.closeTab]!();
    Future<void> overDialog(Type behind) async {
      final dialog = showDialog<void>(
        context: tester.element(find.byType(TabStrip)),
        builder: (context) => const AlertDialog(title: Text('Rename')),
      );
      await tester.pumpAndSettle();
      closeFromMenu();
      await tester.pumpAndSettle();
      expectOne(find.text('Rename'));
      expectOne(find.byType(behind));
      Navigator.of(tester.element(find.text('Rename'))).pop();
      await dialog;
      await tester.pumpAndSettle();
    }

    await press(tester, LogicalKeyboardKey.keyD);
    await overDialog(DiffView);
    await press(tester, LogicalKeyboardKey.comma);
    await overDialog(SettingsPage);
    closeFromMenu();
    await tester.pumpAndSettle();
    expectNone(find.byType(SettingsPage));
    expectOne(find.byType(DiffView));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a request of a thread that is not shown is announced on a New '
      'tab, and Open shows the thread', (tester) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    await press(tester, LogicalKeyboardKey.keyT);
    expect(bar(tester), ['Plan', 'Fix login', '[New tab]']);

    await ask(tester, 'thread-1');
    session.notice.value!.open!();
    await tester.pumpAndSettle();
    expect(bar(tester), ['Plan', '[Fix login]']);
    expectOne(find.byType(ChatView));

    await press(tester, LogicalKeyboardKey.keyT);
    await ask(tester, 'thread-2');
    session.notice.value!.open!();
    await tester.pumpAndSettle();
    expect(bar(tester), ['Plan', 'Fix login', '[Add tests]']);

    final told = session.notices.value.length;
    await ask(tester, 'thread-1');
    expect(session.notices.value, hasLength(told + 1));
    await ask(tester, 'thread-2');
    expect(session.notices.value, hasLength(told + 1));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('Open on a notice finds the thread behind an unsent draft and on '
      'another agent host', (tester) async {
    await show(tester);
    final there = FakeAgentHost()
      ..environment = 'env-remote'
      ..threadList = [threadOf('thread-1', title: 'Tune cache')]
      ..sessions['thread-1'] = (FakeSession()..sessionTitle = 'Tune cache');
    await session.addHost('remote', there);
    await tester.pumpAndSettle();
    Future<void> openFromNewTab(
      String thread, {
      String on = fakeEnvironment,
    }) async {
      await press(tester, LogicalKeyboardKey.keyT);
      await ask(tester, thread, on: on);
      session.notice.value!.open!();
      await tester.pumpAndSettle();
    }

    expect(session.thread.draft, isTrue);
    await openFromNewTab('thread-1');
    expect(bar(tester), contains('[Fix login]'));
    expect(session.thread.session, isNotNull);
    await openFromNewTab('thread-1', on: 'env-remote');
    expect(bar(tester), contains('[Tune cache]'));
    expect(session.thread.key, (environment: 'env-remote', thread: 'thread-1'));
    expect(session.thread.session, isNotNull);
    await openFromNewTab('thread-2');
    expect(bar(tester), contains('[Add tests]'));
    expect(session.thread.session, isNotNull);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets(
    'Open on a notice whose thread cannot be found says so in the tab '
    'of that thread',
    (tester) async {
      await show(tester);
      await tap(tester, find.bySemanticsLabel('Messages'));
      await tap(tester, row('Fix login'));
      await press(tester, LogicalKeyboardKey.keyT);
      await ask(tester, 'thread-gone');
      session.notice.value!.open!();
      await tester.pumpAndSettle();
      expect(session.thread.key, (
        environment: fakeEnvironment,
        thread: 'thread-gone',
      ));
      expect(session.thread.openFailed.value, isTrue);
      expect(bar(tester), hasLength(2));
      expect(bar(tester).first, 'Fix login');
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('an agent opens in a new tab from its menu', (tester) async {
    await show(
      tester,
      ['Plan'],
      [agentOf('news-bot', title: 'Avalon', thread: 'thread-2')],
    );
    await tap(tester, find.bySemanticsLabel('Messages'));
    await tap(tester, row('Avalon'), buttons: kSecondaryButton);
    await tap(tester, find.text('Open in new tab'));
    expect(bar(tester), ['Plan', '[Avalon]']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  for (final (label, repositoryRow) in [
    ('Start thread from this issue', IssueRow(_issue)),
    ('Start thread on this branch', const RemoteBranchRow(_branch)),
    ('Checkout…', PullRequestRow(_pull)),
    ('Fix findings', PullRequestRow(_pull)),
    ('Ask a question', PullRequestRow(_pull)),
    ('Explain this PR', PullRequestRow(_pull)),
  ]) {
    testWidgets('$label in a repository Source shows the new thread in a tab '
        'beside the Source', (tester) async {
      final git = await showSource(tester);
      final source = await openSource(tester);
      await choose(tester, git, repositoryRow, label);
      if (label == 'Checkout…') await tap(tester, find.text('Local'));
      expect(bar(tester), [source, '[New thread]']);
      expect(library(tester), isFalse);
      expectOne(find.byType(ChatView));
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  for (final label in ['Ask a question', 'Explain this PR', 'Fix findings']) {
    testWidgets('$label in a repository Source shows the open thread of its '
        'project, whose composer it fills', (tester) async {
      final git = await showSource(tester);
      await session.loadStart();
      await session.openListed(session.recent.value.single);
      await tester.pumpAndSettle();
      expect(bar(tester), ['[Fix login]']);
      final source = await openSource(tester);
      await choose(tester, git, PullRequestRow(_pull), label);
      expect(bar(tester), [source, '[Fix login]']);
      expect(library(tester), isFalse);
      expectOne(find.byType(ChatView));
      expect(session.thread.diff.comments.value, isNotEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  const command = LogicalKeyboardKey.metaLeft;

  testWidgets('⌘⌥⏎ sends in the thread and starts the next one in its tab, and '
      '⌘⏎ starts that one in the background, whose notice shows it from any '
      'tab', (tester) async {
    await show(tester, ['Plan']);
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    await type(tester, 'Run the build');
    await press(
      tester,
      LogicalKeyboardKey.enter,
      held: [command, LogicalKeyboardKey.altLeft],
    );
    expect(host.sessions['thread-1']!.calls, contains('send Run the build'));
    expect(bar(tester), ['Plan', '[New thread]']);

    await type(tester, 'Write the notes');
    await press(tester, LogicalKeyboardKey.enter);
    final started = host.startThreads.single;
    expect(bar(tester), ['Plan', '[New thread]']);
    expect(session.thread.draft, isTrue);
    expect(session.notice.value?.text, 'Started in background');

    final open = session.notice.value!.open!;
    await tap(tester, tab('Plan'));
    open();
    await tester.pumpAndSettle();
    expect(session.thread.key.thread, started);
    expect(bar(tester), ['Plan', '[Session]', 'New thread']);
    expectOne(find.byType(ChatView));
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a start in the background that fails shows its draft from any '
      'tab', (tester) async {
    await show(tester, ['Plan']);
    await commandTap(tester, row('Plan'));
    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    session.newSession(start: (address: null, root: acmeRoot));
    await tester.pumpAndSettle();
    host.openError = 'the host is busy';
    await type(tester, 'Write the notes');
    await press(tester, LogicalKeyboardKey.enter);
    final open = session.notice.value!.open!;
    await tap(tester, tab('Plan'));
    open();
    await tester.pumpAndSettle();
    expect(bar(tester), ['Plan', '[New thread]', 'New thread']);
    expect(session.composerDrafts.composer.text, 'Write the notes');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  for (final (name, held) in [
    ('⌘⏎', [command]),
    ('⌘⌥⏎', [command, LogicalKeyboardKey.altLeft]),
  ]) {
    testWidgets('$name does not leave its thread once another tab shows', (
      tester,
    ) async {
      await show(tester, ['Plan']);
      await tap(tester, find.bySemanticsLabel('Messages'));
      await commandTap(tester, row('Fix login'));
      final sending = host.sessions['thread-1']!.gates['send'] =
          Completer<void>();
      await type(tester, 'Run the build');
      for (final key in held) {
        await tester.sendKeyDownEvent(key);
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      for (final key in held.reversed) {
        await tester.sendKeyUpEvent(key);
      }
      await tester.pump();
      await tester.tap(tab('Plan'));
      await tester.pump(const Duration(milliseconds: 500));
      sending.complete();
      await tester.pumpAndSettle();
      expect(session.thread.key.thread, 'thread-1');
      expect(bar(tester), ['[Plan]', 'Fix login']);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  testWidgets(
    'each tab keeps its prompt, the stash moves one between tabs, and '
    'its menu closes with its tab',
    (tester) async {
      await show(tester, ['Plan']);
      await tap(tester, find.bySemanticsLabel('Messages'));
      await commandTap(tester, row('Fix login'));
      await type(tester, 'Plan the release');
      await commandTap(tester, row('Add tests'));
      await type(tester, 'Cover the parser');

      await tap(tester, tab('Fix login'));
      expect(session.composerDrafts.composer.text, 'Plan the release');
      await tap(tester, composer);
      await press(tester, LogicalKeyboardKey.keyS);
      expect(session.composerDrafts.composer.text, isEmpty);
      await tap(tester, tab('Add tests'));
      expect(session.composerDrafts.composer.text, 'Cover the parser');
      await type(tester, '');
      await press(tester, LogicalKeyboardKey.keyS);
      expect(session.composerDrafts.composer.text, 'Plan the release');
      await press(tester, LogicalKeyboardKey.keyS);
      await tap(tester, tab('Fix login'));
      expect(session.composerDrafts.composer.text, isEmpty);

      final entry = find.byTooltip('Delete stashed prompt');
      await tap(tester, find.byKey(const Key('stash badge')));
      expectOne(entry);
      await press(
        tester,
        LogicalKeyboardKey.tab,
        held: [LogicalKeyboardKey.controlLeft, LogicalKeyboardKey.shiftLeft],
      );
      expect(bar(tester).first, '[Plan]');
      expectNone(entry);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets(
    '⌘⇧M from a Page shows the thread in its own tab with its models',
    (tester) async {
      await show(tester, ['Plan']);
      await tap(tester, find.bySemanticsLabel('Messages'));
      await commandTap(tester, row('Fix login'));
      await tap(tester, tab('Plan'));
      await press(
        tester,
        LogicalKeyboardKey.keyM,
        held: [command, LogicalKeyboardKey.shiftLeft],
      );
      expect(bar(tester), ['Plan', '[Fix login]']);
      expectOne(find.byKey(const Key('model picker')));
      await press(
        tester,
        LogicalKeyboardKey.tab,
        held: [LogicalKeyboardKey.controlLeft],
      );
      expect(bar(tester), ['[Plan]', 'Fix login']);
      expectNone(find.byKey(const Key('model picker')));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('Close others leaves the tab it was asked on', (tester) async {
    await show(tester, ['Plan', 'Notes', 'Ideas']);
    await commandTap(tester, row('Notes'));
    await commandTap(tester, row('Ideas'));
    await tap(tester, tab('Notes'), buttons: kSecondaryButton);
    await tap(tester, find.text('Close others'));
    expect(bar(tester), ['[Notes]']);
    expect(kit.workspace.open.value?.page, 'page-Notes');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('⌃Tab and ⌥⌘→ step through the tabs, also in a thread, and ⌘⇧] '
      'steps through the threads', (tester) async {
    await show(tester, ['Plan', 'Notes']);
    await commandTap(tester, row('Notes'));
    const control = LogicalKeyboardKey.controlLeft;
    await press(tester, LogicalKeyboardKey.tab, held: [control]);
    expect(bar(tester), ['[Plan]', 'Notes']);
    await press(
      tester,
      LogicalKeyboardKey.tab,
      held: [control, LogicalKeyboardKey.shiftLeft],
    );
    expect(bar(tester), ['Plan', '[Notes]']);

    await tap(tester, find.bySemanticsLabel('Messages'));
    await commandTap(tester, row('Fix login'));
    await press(tester, LogicalKeyboardKey.tab, held: [control]);
    expect(bar(tester), ['[Plan]', 'Notes', 'Fix login']);
    await press(
      tester,
      LogicalKeyboardKey.tab,
      held: [control, LogicalKeyboardKey.shiftLeft],
    );
    expect(bar(tester), ['Plan', 'Notes', '[Fix login]']);

    const thread = [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.shiftLeft];
    await press(tester, LogicalKeyboardKey.bracketRight, held: thread);
    expect(bar(tester), ['Plan', 'Notes', '[Add tests]']);
    await press(tester, LogicalKeyboardKey.bracketRight, held: thread);
    expect(bar(tester), ['Plan', 'Notes', '[Fix login]']);
    await press(tester, LogicalKeyboardKey.bracketLeft, held: thread);
    expect(bar(tester), ['Plan', 'Notes', '[Add tests]']);
    await press(tester, LogicalKeyboardKey.bracketLeft, held: thread);

    const step = [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.altLeft];
    await press(tester, LogicalKeyboardKey.arrowRight, held: step);
    expect(bar(tester), ['[Plan]', 'Notes', 'Fix login']);
    await press(tester, LogicalKeyboardKey.arrowLeft, held: step);
    expect(bar(tester), ['Plan', 'Notes', '[Fix login]']);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('dragging a tab moves it', (tester) async {
    await show(tester, ['Plan', 'Notes', 'Ideas']);
    await commandTap(tester, row('Notes'));
    await commandTap(tester, row('Ideas'));
    final drag = await tester.startGesture(
      tester.getCenter(tab('Plan')),
      kind: PointerDeviceKind.mouse,
    );
    for (var step = 0; step < 10; step++) {
      await drag.moveBy(const Offset(WsMetrics.widthTab / 5, 0));
      await tester.pump();
    }
    await drag.up();
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.page, 'page-Plan');
    expect([
      for (final title in ['Notes', 'Ideas', 'Plan'])
        tester.getCenter(tab(title)).dx,
    ], isSorted);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('the keyboard reaches the bar, moves through it, closes a tab '
      'and stays on the bar', (tester) async {
    await show(tester, ['Plan', 'Notes', 'Ideas']);
    await commandTap(tester, row('Notes'));
    await commandTap(tester, row('Ideas'));
    String? focused() => switch (FocusManager.instance.primaryFocus?.context) {
      final context? =>
        context.findAncestorWidgetOfExactType<Tooltip>()?.message,
      null => null,
    };
    for (var press = 0; press < 60 && focused() != 'Ideas'; press++) {
      await key(tester, LogicalKeyboardKey.tab);
    }
    expect(focused(), 'Ideas');
    await key(tester, LogicalKeyboardKey.arrowLeft);
    expect((focused(), bar(tester).last), ('Notes', '[Ideas]'));
    await key(tester, LogicalKeyboardKey.enter);
    expect((focused(), bar(tester)[1]), ('Notes', '[Notes]'));
    await key(tester, LogicalKeyboardKey.backspace);
    expect(bar(tester), ['Plan', '[Ideas]']);
    expect(focused(), 'Ideas');
    await press(
      tester,
      LogicalKeyboardKey.arrowLeft,
      held: [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.shiftLeft],
    );
    expect(
      tester.getCenter(tab('Ideas')).dx,
      lessThan(tester.getCenter(tab('Plan')).dx),
    );
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a screen reader finds a tab bar with named tabs, the selected '
      'one marked, and a Close on each', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(tester, ['Plan', 'Notes']);
    await commandTap(tester, row('Notes'));
    final plan = tester.getSemantics(tabs().first);
    expect(plan.role, SemanticsRole.tab);
    expect(plan, isSemantics(label: 'Plan', isSelected: false));
    expect(
      tester.getSemantics(tabs().last),
      isSemantics(label: 'Notes', isSelected: true),
    );
    expect(plan.parent?.role, SemanticsRole.tabBar);
    tester.semantics.tap(find.semantics.byLabel('Close Notes'));
    await tester.pumpAndSettle();
    expect(bar(tester), ['[Plan]']);
    semantics.dispose();
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('many tabs shrink, then scroll, with the selected one in view', (
    tester,
  ) async {
    final pages = [for (var at = 0; at < 20; at++) 'Page $at'];
    await show(tester, pages);
    double width() => tester.getSize(tabs().first).width;
    expect(width(), WsMetrics.widthTab);
    for (final title in pages.skip(1)) {
      kit.workspace.openAside!(() => kit.workspace.openPageById('page-$title'));
      await tester.pumpAndSettle();
    }
    expect(width(), WsMetrics.widthTabMin);
    final strip = tester.getRect(find.byType(TabStrip));
    Rect of(String title) => tester.getRect(tab(title));
    expect(strip.contains(of('Page 19').center), isTrue);
    await press(
      tester,
      LogicalKeyboardKey.arrowRight,
      held: [LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.altLeft],
    );
    expect(bar(tester).first, '[Page 0]');
    expect(strip.contains(of('Page 0').center), isTrue);
  });
}

final isSorted = predicate<List<double>>(
  (values) =>
      [for (var at = 1; at < values.length; at++) values[at - 1] < values[at]]
          .every((sorted) => sorted),
  'is sorted',
);
