import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/tabs/open_tabs.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

class _Folders() extends ThreadFolders {
  this : super('/threads');

  @override
  Future<String> create() async => '/threads/new';
}

void main() {
  late CoreWorkspace core;
  late WorkspaceState workspace;
  late FakeAgentHost host;
  late SessionState session;
  late OpenTabs tabs;
  late String area;

  Future<void> start(
    WidgetTester tester, {
    Map<String, String> device = const {},
    CoreWorkspace? again,
    bool connected = true,
    String? expectedPage,
  }) async {
    core = again ?? CoreWorkspace();
    if (again != null) core.reopen();
    for (final MapEntry(:key, :value) in device.entries) {
      core.now((bridge) => bridge.remember(key: key, value: value));
    }
    workspace = WorkspaceState(core.bridge);
    workspace.open.value = await workspace.start();
    host = FakeAgentHost()
      ..threadList = [
        threadOf('thread-1', title: 'Fix login'),
        threadOf('thread-2', title: 'Add tests'),
      ];
    host.sessions['thread-1'] = FakeSession()..sessionTitle = 'Fix login';
    host.sessions['thread-2'] = FakeSession()..sessionTitle = 'Add tests';
    session = SessionState(connected ? host : null, folders: _Folders());
    await tester.pump();
    if (connected) await session.loadStart();
    await tester.pump();
    area = workspace.areas.value.first.id;
    tabs = OpenTabs(session: session, workspace: workspace);
    if (expectedPage != null) expect(workspace.open.value?.page, expectedPage);
    session.showThread = () => tabs.aside(() {
      workspace.open.value = null;
      tabs.arrive();
    });
    await tester.pump();
    addTearDown(session.dispose);
  }

  Future<void> quit(WidgetTester tester) async {
    tabs.dispose();
    var closed = false;
    workspace.dispose().whenComplete(() => closed = true).ignore();
    await answer(tester, 'The end of the Workspace', () => closed);
  }

  Future<String> page(WidgetTester tester, String title) async {
    final id = newId();
    await workspace.apply(
      mutation(.createPage, area: area, text: title, id: id),
    );
    await tester.pump();
    return id;
  }

  HostThread listed(String id) =>
      session.recent.value.firstWhere((listed) => listed.thread.id == id);

  Future<void> open(WidgetTester tester, String page) async {
    workspace.open.value = OpenPage(area, page);
    await tester.pump();
  }

  Future<void> openThread(WidgetTester tester, String id) async {
    workspace.open.value = null;
    tabs.arrive();
    await session.openListed(listed(id));
    await tester.pump();
  }

  Future<void> aside(WidgetTester tester, String page) async {
    tabs.aside(() => workspace.open.value = OpenPage(area, page));
    await tester.pump();
  }

  List<String> titles() => [for (final tab in tabs.all) tab.label.title];

  String shown() => tabs.selected.label.title;

  String bar() => [
    for (final tab in tabs.all)
      identical(tab, tabs.selected) ? '[${tab.label.title}]' : tab.label.title,
  ].join(', ');

  testWidgets('restart keeps the active tab beyond the limit', (tester) async {
    await start(tester);
    await open(tester, await page(tester, 'First'));
    for (var i = 2; i <= 101; i++) {
      await aside(tester, await page(tester, 'Plan $i'));
    }
    await quit(tester);
    await start(tester, again: core);
    expect(tabs.all, hasLength(100));
    expect(shown(), 'Plan 101');
  });

  Future<(String, String)> moveRow(
    WidgetTester tester, {
    required bool purge,
    bool background = false,
  }) async {
    await start(tester);
    final from = (await workspace.apply(
      mutation(.createTable, area: area, text: 'Open'),
    )).block!;
    final to = (await workspace.apply(
      mutation(.createTable, area: area, text: 'Closed'),
    )).block!;
    final row = (await workspace.apply(mutation(.addRow, block: from))).row!;
    await workspace.openRow(from, row);
    await tester.pumpAndSettle();
    final ticket = workspace.open.value!.page;
    expect(workspace.open.value!.rowOf, from);
    await (background ? aside : open)(tester, await page(tester, 'Notes'));
    core.person({
      'MoveRows': {
        'from': from,
        'to': to,
        'rows': [row],
        'fields': [],
      },
    });
    await tester.pumpAndSettle();
    final deletion = await workspace.apply(mutation(.deleteTable, block: from));
    if (purge) await core.bridge.purgeTrash(action: deletion.action);
    await tester.pumpAndSettle();
    expect(core.ask(.rowPage, page: ticket).rowPage!.table, to);
    return (ticket, to);
  }

  testWidgets(
    'restart follows a background row after its old Table is purged',
    (tester) async {
      final (ticket, to) = await moveRow(tester, purge: true, background: true);
      await quit(tester);
      await start(tester, again: core);
      await tester.pumpAndSettle();
      expect(tabs.all, hasLength(2));
      tabs.select(tabs.all.first);
      await tester.pumpAndSettle();
      expect(workspace.open.value?.page, ticket);
      expect(workspace.open.value?.rowOf, to);
    },
  );

  for (final purge in [false, true]) {
    testWidgets('Back follows a moved row with old Table purged $purge', (
      tester,
    ) async {
      final (ticket, to) = await moveRow(tester, purge: purge);
      tabs.go(-1);
      await tester.pumpAndSettle();
      expect(workspace.open.value?.page, ticket);
      expect(workspace.open.value?.rowOf, to);
    });
  }

  testWidgets('opening something shows it in the current tab, aside puts it '
      'into its own tab, and what is open is never opened twice', (
    tester,
  ) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    await open(tester, plan);
    expect(titles(), ['Plan']);
    await open(tester, notes);
    expect(titles(), ['Notes']);

    await aside(tester, plan);
    expect(bar(), 'Notes, [Plan]');
    await openThread(tester, 'thread-1');
    expect(bar(), 'Notes, [Fix login]');

    await open(tester, notes);
    expect(bar(), '[Notes], Fix login');
    await aside(tester, notes);
    expect(titles(), ['Notes', 'Fix login']);
    workspace.newPage(area);
    await tester.pump();
    await workspace.duplicatePage(plan);
    await tester.pump();
    expect(titles(), ['Notes', 'Plan copy', 'Fix login']);
  });

  testWidgets('an agent left while it was created reopens its thread', (
    tester,
  ) async {
    await start(tester);
    await open(tester, await page(tester, 'Plan'));
    tabs.aside(() {
      workspace.open.value = null;
      tabs.arrive();
      session.agents.compose();
    });
    await tester.pump();
    session.thread.model.value = choiceOf('claude-opus-5-5');
    final creating = host.gates['agentStart'] = Completer<void>();
    final sent = session.thread.send('Watch the feeds');
    await tester.pump();
    final id = host.agentStartThreads.single;
    tabs.select(tabs.all.first);
    await tester.pump();
    host.threadList = [...host.threadList, threadOf(id)];
    creating.complete();
    expect(await sent, isTrue);
    await tester.pump();
    tabs.select(tabs.all.last);
    await tester.pump();
    expect(session.thread.key.thread, id);
  });

  testWidgets('a thread opened from a Conversation gets its own tab', (
    tester,
  ) async {
    await start(tester);
    await open(tester, await page(tester, 'Plan'));
    final beside = SessionState.beside(session);
    await beside.openListed(listed('thread-1'));
    await tester.pump();
    expect(bar(), 'Plan, [Fix login]');
    await beside.dispose();
  });

  testWidgets(
    'back and forward go through what was shown in the tab, Pages and '
    'threads alike, and pass by what is gone',
    (tester) async {
      await start(tester);
      final plan = await page(tester, 'Plan');
      final notes = await page(tester, 'Notes');
      await open(tester, plan);
      expect(tabs.canGo(-1), isTrue, reason: 'the Page shown first');
      await open(tester, notes);
      await openThread(tester, 'thread-1');
      await openThread(tester, 'thread-2');

      Future<void> go(int by, String expected) async {
        tabs.go(by);
        await tester.pumpAndSettle();
        expect(bar(), '[$expected]');
      }

      await go(-1, 'Fix login');
      await go(-1, 'Notes');
      await go(1, 'Fix login');
      await go(-1, 'Notes');
      await go(-1, 'Plan');
      await go(1, 'Notes');
      expect(tabs.canGo(1), isTrue);
      await open(tester, plan);
      expect(tabs.canGo(1), isFalse, reason: 'something else was opened');

      await workspace.deletePage(area, notes);
      await tester.pumpAndSettle();
      await go(-1, 'Untitled');
    },
  );

  testWidgets('Back skips a listed Page that can no longer be opened', (
    tester,
  ) async {
    await start(tester);
    final first = workspace.open.value!.page;
    await open(tester, await page(tester, 'Plan'));
    await open(tester, await page(tester, 'Notes'));
    await tester.pumpAndSettle();
    core.refuseNextQuery = .views;
    tabs.go(-1);
    await tester.pumpAndSettle();
    expect(workspace.open.value?.page, first);
  });

  testWidgets('a new Page opens in its own tab beside the current one', (
    tester,
  ) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    await open(tester, plan);
    workspace.newPage(area);
    await tester.pump();
    expect(bar(), 'Plan, [New Page]');
    await workspace.rename(workspace.open.value!.page, 'L');
    await tester.pump();
    expect(bar(), 'Plan, [L]');
    await workspace.duplicatePage(plan);
    await tester.pump();
    expect(tabs.all, hasLength(3));
  });

  testWidgets('closing shows the next tab, reopening brings the tab back to '
      'its place, and the last tab leaves a New tab', (tester) async {
    await start(tester);
    await open(tester, await page(tester, 'One'));
    await aside(tester, await page(tester, 'Two'));
    await aside(tester, await page(tester, 'Three'));
    tabs.select(tabs.all[1]);
    await tester.pump();

    expect(tabs.close(tabs.selected), isTrue);
    await tester.pump();
    expect(bar(), 'One, [Three]');
    tabs.reopen();
    await tester.pump();
    expect(bar(), 'One, [Two], Three');
    expect(tabs.canReopen, isFalse);

    tabs.closeOthers(tabs.all.first);
    await tester.pump();
    expect(bar(), '[One]');
    expect(tabs.close(tabs.selected), isTrue);
    await tester.pump();
    expect(titles(), ['New tab']);
    expect(tabs.close(tabs.selected), isFalse);
    tabs
      ..reopen()
      ..reopen();
    await tester.pump();
    expect(titles(), isNot(contains('New tab')));
  });

  testWidgets('unsent text stays when its tab is left or closed', (
    tester,
  ) async {
    await start(tester);
    await openThread(tester, 'thread-1');
    session.composerDrafts.composer.text = 'Try again';
    await aside(tester, await page(tester, 'Plan'));
    tabs.close(tabs.all.first);
    await tester.pump();
    session.newSession();
    session.composerDrafts.composer.text = 'Later';
    tabs.reopen();
    await tester.pump();
    expect(session.composerDrafts.composer.text, 'Try again');

    tabs.aside(() {
      session.newSession();
      tabs.arrive();
    });
    await tester.pump();
    expect(shown(), 'New thread');
    expect(session.composerDrafts.composer.text, 'Later');
    tabs.select(tabs.all.first);
    await tester.pump();
    tabs.select(tabs.all.firstWhere((tab) => tab.label.title == 'New thread'));
    await tester.pump();
    expect(session.composerDrafts.composer.text, 'Later');
  });

  testWidgets('a tab whose Page or thread is gone disappears quietly', (
    tester,
  ) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    await open(tester, plan);
    await aside(tester, notes);
    tabs.aside(() => showThread(session, listed('thread-1'), workspace, tabs));
    await tester.pump();
    expect(titles(), ['Plan', 'Notes', 'Fix login']);

    await workspace.apply(mutation(.deletePage, page: plan));
    await tester.pump();
    await tester.pump();
    expect(titles(), ['Notes', 'Fix login']);

    host.threadList = [threadOf('thread-2', title: 'Add tests')];
    await session.loadThreads();
    await tester.pump();
    await tester.pump();
    expect(bar(), '[Notes]');
    expect(session.notice.value, isNull);
  });

  testWidgets('deleting the shown Page or thread shows the tab beside it', (
    tester,
  ) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    await open(tester, notes);
    await aside(tester, plan);
    await workspace.deletePage(area, plan);
    await tester.pump();
    expect(titles(), ['Notes']);

    tabs.aside(() => showThread(session, listed('thread-1'), workspace, tabs));
    await tester.pump();
    await session.delete(listed('thread-1'), worktree: false);
    await tester.pump();
    expect(bar(), '[Notes]');
  });

  testWidgets('tabs return after a restart, and a thread waits for its agent '
      'host', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    await workspace.setPageIcon(plan, '🌱');
    await open(tester, plan);
    tabs.aside(() => showThread(session, listed('thread-1'), workspace, tabs));
    await tester.pump();
    await tester.pump();
    await quit(tester);

    await start(tester, again: core, connected: false);
    expect(bar(), 'Plan, [Fix login]');
    expect(tabs.all.first.label.icon, '🌱');
    expect((tabs.waiting, workspace.open.value), (true, null));

    await session.addHost(null, host);
    await tester.pump();
    await tester.pump();
    expect(tabs.waiting, isFalse);
    expect(session.thread.key.thread, 'thread-1');
    expect(titles(), ['Plan', 'Fix login']);

    tabs.select(tabs.all.first);
    await tester.pump();
    await tester.pump();
    await quit(tester);
    await start(tester, again: core);
    expect((shown(), workspace.open.value?.page), ('Plan', plan));

    workspace.newPage(area);
    await tester.pump();
    await tester.pump();
    await quit(tester);
    await start(tester, again: core);
    expect(bar(), contains('[New tab]'));
  });

  testWidgets(
    'a deleted active Page gives way to the next tab before display',
    (tester) async {
      await start(tester);
      final old = await page(tester, 'Old');
      final next = await page(tester, 'Next');
      await open(tester, old);
      await aside(tester, next);
      tabs.select(tabs.all.first);
      await tester.pump();
      await quit(tester);
      core.reopen();
      core.now(
        (bridge) => bridge.apply(mutation: mutation(.deletePage, page: old)),
      );
      await start(tester, again: core, expectedPage: next);
      expect(titles(), ['Next']);
    },
  );

  testWidgets('the tab of a Table deleted before a restart goes with it', (
    tester,
  ) async {
    await start(tester);
    final made = await workspace.apply(
      mutation(.createTable, area: area, text: 'Costs'),
    );
    await tester.pump();
    tabs.aside(() => workspace.open.value = OpenPage.table(made.block!));
    await tester.pump();
    tabs.select(tabs.all.first);
    await tester.pump();
    expect(titles(), contains('Costs'));
    await quit(tester);
    core.reopen();
    core.now(
      (bridge) =>
          bridge.apply(mutation: mutation(.deleteTable, block: made.block)),
    );
    await start(tester, again: core);
    await tester.pump();
    expect(titles(), isNot(contains('Costs')));
  });

  testWidgets('tabs that cannot be read back leave the first Page', (
    tester,
  ) async {
    await start(
      tester,
      device: {
        'tabs': jsonEncode({'count': 3, 'selected': 7}),
        'tab/0': 'not json',
        'tab/1': jsonEncode({'later': 'kind'}),
      },
    );
    expect(tabs.all, hasLength(1));
  });
}

void showThread(
  SessionState session,
  HostThread listed,
  WorkspaceState workspace,
  OpenTabs tabs,
) {
  workspace.open.value = null;
  tabs.arrive();
  session.openListed(listed).ignore();
}
