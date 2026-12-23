import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/tabs/open_tabs.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'core_workspace.dart';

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

  BridgeApplied change(BridgeMutation mutation) =>
      core.now((bridge) => bridge.apply(mutation: mutation));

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

  testWidgets('each tab goes back on its own, and what another tab holds is '
      'shown there', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    final ideas = await page(tester, 'Ideas');
    await open(tester, plan);
    await open(tester, notes);
    await aside(tester, ideas);
    expect(tabs.canGo(-1), isFalse);
    await aside(tester, plan);
    tabs.select(tabs.all.first);
    await tester.pumpAndSettle();
    expect(bar(), '[Notes], Ideas, Plan');
    tabs.go(-1);
    await tester.pumpAndSettle();
    expect(bar(), 'Notes, Ideas, [Plan]');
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

  testWidgets('an unsaved Page gives its tab to what opens there, and leaves '
      'nothing behind when it is left or closed', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    await open(tester, plan);
    Future<void> add() async {
      workspace.newPage(area);
      await tester.pump();
      expect(bar(), 'Plan, [New Page]');
    }

    await add();
    await workspace.duplicatePage(plan);
    await tester.pump();
    expect(bar(), 'Plan, [Plan copy]');
    expect(tabs.canGo(-1), isFalse);
    tabs.close(tabs.selected);
    await tester.pump();

    await add();
    final unsaved = workspace.open.value!.page;
    tabs.select(tabs.all.first);
    await tester.pump();
    expect(bar(), '[Plan], New Page');
    workspace.newPage(area);
    await tester.pump();
    expect(bar(), 'Plan, [New Page]');
    expect(workspace.open.value!.page, unsaved);
    expect(workspace.open.value!.fresh, isTrue);
    await open(tester, notes);
    expect(bar(), 'Plan, [Notes]');
    tabs.close(tabs.selected);
    await tester.pump();

    await add();
    tabs.close(tabs.selected);
    await tester.pump();
    expect(bar(), '[Plan]');
    tabs.reopen();
    await tester.pump();
    expect(bar(), 'Plan, [Notes]');
    expect(core.pagesOf(area), hasLength(4));
  });

  testWidgets('an unsaved Page returns as a New tab after a restart', (
    tester,
  ) async {
    await start(tester);
    await open(tester, await page(tester, 'Plan'));
    workspace.newPage(area);
    await tester.pump();
    await tester.pump();
    await quit(tester);
    await start(tester, again: core);
    expect(bar(), 'Plan, [New tab]');
  });

  testWidgets('a thread opened from a Conversation stands beside the Page, and '
      'a new thread in the background changes no tab', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    await open(tester, plan);
    final beside = SessionState.beside(session);
    await beside.openListed(listed('thread-1'));
    await tester.pump();
    expect(bar(), 'Plan, [Fix login]');

    tabs.select(tabs.all.first);
    await tester.pump();
    expect(workspace.open.value?.page, plan);
    session.newSession();
    await tester.pump();
    expect(bar(), '[Plan], Fix login');

    tabs.select(tabs.all.last);
    await tester.pump();
    expect(session.thread.key.thread, 'thread-1');
    expect(workspace.open.value, isNull);
    await beside.dispose();
  });

  testWidgets('titles and icons follow renames', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    await open(tester, plan);
    await workspace.rename(plan, 'Roadmap');
    await workspace.setPageIcon(plan, '🌱');
    await tester.pump();
    await tester.pump();
    expect(titles(), ['Roadmap']);
    expect(tabs.selected.label.icon, '🌱');

    await openThread(tester, 'thread-1');
    session.thread.sessionTitle.value = 'Fix the login page';
    await tester.pump();
    expect(titles(), ['Fix the login page']);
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

  testWidgets('a New tab becomes what is opened in it', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    final notes = await page(tester, 'Notes');
    await open(tester, plan);
    tabs.openNew();
    await tester.pump();
    expect(bar(), 'Plan, [New tab]');
    session.newSession();
    await tester.pump();
    expect(shown(), 'New tab');

    await open(tester, notes);
    expect(titles(), ['Plan', 'Notes']);
    tabs.openNew();
    await tester.pump();
    await open(tester, plan);
    expect(bar(), '[Plan], Notes');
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

  testWidgets('moving a tab keeps the shown one shown', (tester) async {
    await start(tester);
    await open(tester, await page(tester, 'One'));
    await aside(tester, await page(tester, 'Two'));
    await aside(tester, await page(tester, 'Three'));
    tabs.move(2, 0);
    await tester.pump();
    expect(bar(), '[Three], One, Two');
    tabs.step(-1);
    await tester.pump();
    expect(shown(), 'Two');
    tabs.step(1);
    await tester.pump();
    expect(shown(), 'Three');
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

  testWidgets('an agent created without a project opens again in the tab that '
      'was left while it was created', (tester) async {
    await start(tester);
    final plan = await page(tester, 'Plan');
    await open(tester, plan);
    tabs.aside(() {
      workspace.open.value = null;
      tabs.arrive();
      session.agents.compose();
    });
    await tester.pump();
    final draft = session.thread;
    draft.model.value = choiceOf('claude-opus-5-5');
    final creating = host.gates['agentStart'] = Completer<void>();
    final sent = draft.send('Watch the feeds');
    await tester.pump();
    final id = host.agentStartThreads.single;

    tabs.select(tabs.all.first);
    await tester.pump();
    host.threadList = [...host.threadList, threadOf(id, title: 'Feeds')];
    creating.complete();
    expect(await sent, isTrue);
    await tester.pump();
    expect(bar(), '[Plan], New agent');

    tabs.select(tabs.all.last);
    await tester.pump();
    expect(tabs.waiting, isFalse);
    expect(session.thread.key.thread, id);
  });

  for (final what in ['Table', 'App']) {
    testWidgets('the tab of the last $what goes with it, also when it went '
        'before a restart', (tester) async {
      await start(tester);
      final plan = await page(tester, 'Plan');
      final (open, gone) = switch (what) {
        'Table' => () {
          final table = change(
            mutation(.createTable, area: area, text: 'Costs'),
          ).block!;
          return (OpenPage.table(table), mutation(.deleteTable, block: table));
        }(),
        _ => () {
          final view = core.addApp(plan, 'Habits');
          return (
            OpenPage.app(plan, core.apps.single.id, 'Habits'),
            mutation(.removeView, page: plan, view: view),
          );
        }(),
      };
      await tester.pump();
      workspace.open.value = OpenPage(area, plan);
      await tester.pump();
      tabs.aside(() => workspace.open.value = open);
      await tester.pump();
      tabs.select(tabs.all.first);
      await tester.pump();
      expect(tabs.all, hasLength(2));
      final device = {
        for (final key in ['tabs', 'tab/0', 'tab/1'])
          key: core.remembered(key)!,
      };

      change(gone);
      await tester.pump();
      await tester.pump();
      expect(bar(), '[Plan]');
      await quit(tester);

      await start(tester, again: core, device: device);
      await tester.pump();
      expect(bar(), '[Plan]');
    });
  }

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
