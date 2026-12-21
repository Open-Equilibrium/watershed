import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/agent/pull_requests_page.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/workflows_page.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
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
  _actions();
  _search();
}

Finder bar() => find.byKey(const Key('command center'));

Finder inBar(String text) =>
    find.descendant(of: bar(), matching: find.text(text));

Future<void> open(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await tester.pumpAndSettle();
  expect(bar(), findsOneWidget);
}

void _actions() {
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
    await open(tester);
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

void _search() {
  final kit = PageKit();
  final withRail = PageKit(statusBar: true);

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      text,
    );
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  Future<void> enter(WidgetTester tester) async {
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
  }

  testWidgets('the empty query teaches the prefixes', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    const hint = 'Search or ask Tide. / blocks, > actions, @ people and agents';
    expect(
      find.descendant(of: bar(), matching: find.text(hint, findRichText: true)),
      findsOneWidget,
    );
  });

  testWidgets('Escape or a click outside closes it and gives the focus back', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 2));
    await open(tester);
    expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(bar(), findsNothing);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);

    await open(tester);
    await tester.tapAt(const Offset(20, 880));
    await tester.pumpAndSettle();
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('settings')), findsNothing);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  testWidgets('a thread is found by its title under Threads, and ⏎ opens it', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login'),
        threadOf('two', title: 'Add tests'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await kit.show(tester, const [], session: state);
    await open(tester);
    await type(tester, 'log');
    expect(inBar('Threads'), findsOneWidget);
    expect(inBar('Fix login'), findsOneWidget);
    expect(inBar('Add tests'), findsNothing);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(host.calls, contains('open one'));
  });

  testWidgets('↓ moves to the next result, and ⏎ takes the highlighted one', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login'),
        threadOf('two', title: 'Login page'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await kit.show(tester, const [], session: state);
    await open(tester);
    await type(tester, 'log');
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    await enter(tester);
    expect(host.calls, contains('open two'));
    expect(host.calls, isNot(contains('open one')));
  });

  testWidgets(
    'a thread found in the Command Center shows the Chat over an open '
    'Page',
    (tester) async {
      final host = FakeAgentHost()
        ..threadList = [threadOf('one', title: 'Fix login')];
      final state = SessionState(host);
      await state.loadStart();
      final workspace = WorkspaceState(FakeWorkspace());
      addTearDown(workspace.dispose);
      workspace.open.value = await workspace.start(show: true);
      await pumpApp(tester, AgentShell(state: state, workspace: workspace));
      expect(workspace.open.value, isNotNull);
      await open(tester);
      await type(tester, 'login');
      await enter(tester);
      expect(bar(), findsNothing);
      expect(workspace.open.value, isNull);
    },
  );

  testWidgets('a thread opened from the Command Center selects Messages and '
      'shows its row', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('one', title: 'Fix login')];
    final state = SessionState(host);
    await state.loadStart();
    await withRail.show(tester, const [], session: state);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Library')),
      isSemantics(isSelected: true),
    );

    await open(tester);
    await type(tester, 'login');
    await enter(tester);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );
    expect(find.byKey(const Key('session-one')).hitTestable(), findsOneWidget);
  });

  testWidgets('a Page opened from the Command Center selects Library', (
    tester,
  ) async {
    await withRail.show(tester, const [TextPart('Plan')]);
    withRail.workspace.open.value = null;
    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );

    await open(tester);
    await type(tester, 'plan');
    await enter(tester);
    expect(withRail.workspace.open.value, isNotNull);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Library')),
      isSemantics(isSelected: true),
    );
  });

  Future<void> releaseReads(WidgetTester tester) async {
    for (var round = 0; round < 4; round++) {
      await tester.pump();
      for (final read in [...kit.fake.deferred!]) {
        if (!read.isCompleted) read.complete();
      }
    }
    await tester.pumpAndSettle();
  }

  testWidgets('Automations opens the Automations dialog', (tester) async {
    await kit.show(tester, [const TextPart('We expect rain on Tuesday.')]);
    await open(tester);
    await type(tester, '>Automations');
    expect(inBar('Automations'), findsOneWidget);
    await enter(tester);
    expect(bar(), findsNothing);
    expect(find.byKey(const Key('automations')), findsOneWidget);
  });

  testWidgets(
    'a Table row is found as a Row in its Table; ⏎ opens the Table on it',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.fake.tables.single.id;
      await open(tester);
      await type(tester, 'electric');
      expect(inBar('Row in Expenses'), findsOneWidget);
      await enter(tester);
      expect(bar(), findsNothing);
      expect(kit.workspace.open.value?.table, table);
      expect(kit.workspace.open.value?.row, 'r2');
    },
  );

  testWidgets(
    'a Media Block’s file name is found; ⏎ opens its Page with the Block selected',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        const MediaPart('Rental agreement.pdf', [1, 2, 3]),
      ]);
      final page = kit.workspace.open.value!.page;
      final media = kit.fake.views[page]!.singleWhere(
        (view) => view.kind == BridgeBlockKind.media,
      );
      await open(tester);
      await type(tester, 'rental');
      expect(inBar('Media'), findsOneWidget);
      expect(inBar('Rental agreement.pdf'), findsOneWidget);
      await enter(tester);
      expect(bar(), findsNothing);
      expect(kit.workspace.open.value?.page, page);
      expect(kit.workspace.currentPage.value?.selected.value, media.id);
    },
  );

  testWidgets('/ lists the Blocks, and ⏎ adds one to the Page', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '/');
    expect(
      find.descendant(of: bar(), matching: find.textContaining('Add to ')),
      findsOneWidget,
      reason: 'one heading over all the new Blocks',
    );
    await type(tester, '/white');
    expect(inBar('Whiteboard'), findsOneWidget);
    expect(inBar('Text'), findsNothing);
    await enter(tester);
    final added = kit.applied(BridgeMutationKind.addWhiteboardBlock).single;
    expect(
      (added.page, added.after),
      (kit.page, kit.fake.views[kit.page]!.first.id),
    );
  });

  testWidgets(
    '/app in the Command Center opens the App picker, and ⏎ adds the App',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        const AppPart('Fitness overview'),
      ]);
      await open(tester);
      await type(tester, '/app');
      await enter(tester);
      expect(bar(), findsNothing);
      expect(find.byKey(const Key('app picker')), findsOneWidget);
      await enter(tester);
      final added = kit.applied(BridgeMutationKind.addAppView).single;
      expect((added.page, added.block), (kit.page, kit.fake.apps.single.id));
    },
  );

  testWidgets('a tap of the Liquid key opens it, and the sidebar does too', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenses),
    ], shortcuts: ShortcutController.memory(ShortcutSettings.liquidKey()));
    expect(find.text('⇪K'), findsOneWidget, reason: 'the hint follows keys');
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape, platform: 'macos');
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyEvent(LogicalKeyboardKey.keyL, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'the Liquid key held with another');
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.pump(const Duration(seconds: 1));
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'a hold shows the shortcuts instead');
    await tester.tap(find.text('Search, run or ask'));
    await tester.pumpAndSettle();
    expect(bar(), findsOneWidget);
    await type(tester, '/table');
    await enter(tester);
    expect(find.byType(Dialog), findsOneWidget);
    await tester.sendKeyDownEvent(liquidKey, platform: 'macos');
    await tester.sendKeyUpEvent(liquidKey, platform: 'macos');
    await tester.pumpAndSettle();
    expect(bar(), findsNothing, reason: 'a dialog keeps the keys');
  });

  testWidgets('a text hit far down a long Page is scrolled to and focused', (
    tester,
  ) async {
    await kit.show(tester, [
      for (var line = 0; line < 80; line++) TextPart('line $line'),
      const TextPart('Book the flat in Alfama'),
    ]);
    await open(tester);
    await type(tester, 'alfa');
    await enter(tester);
    final focused = tester
        .stateList<SectionEditorState>(find.byType(SectionEditor))
        .where((editor) => editor.focus.hasFocus);
    expect(focused.single.model.paras.single.text, 'Book the flat in Alfama');
  });

  Future<(String, BridgePage)> pageWithTextHit(WidgetTester tester) async {
    await kit.show(tester, const [TextPart('Plans')]);
    final area = kit.workspace.open.value!.area;
    await kit.workspace.newPage(area, show: false);
    await kit.workspace.readPages(area);
    final other = kit.workspace
        .pages(area)
        .value
        .firstWhere((page) => page.id != kit.page);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addSection,
        page: other.id,
        text: 'Book the flat in Alfama',
      ),
    );
    return (area, other);
  }

  Future<String> textHitStillOpening(WidgetTester tester) async {
    final (_, other) = await pageWithTextHit(tester);
    kit.fake.deferReads(BridgeQueryKind.views);
    await open(tester);
    await type(tester, 'alfa');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    return other.id;
  }

  testWidgets(
    'a click on the Page title while a text hit is still opening its Page cancels the hit',
    (tester) async {
      await textHitStillOpening(tester);
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.pump();
      for (final release in [...kit.fake.deferred!]) {
        release.complete();
      }
      await tester.pumpAndSettle();
      expect(
        tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .where((editor) => editor.focus.hasFocus),
        isEmpty,
      );
    },
  );

  testWidgets(
    'choosing the open Page from Recent with ⏎ cancels a text hit still opening it',
    (tester) async {
      final other = await textHitStillOpening(tester);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(kit.workspace.open.value?.page, other);
      await releaseReads(tester);
      expect(
        tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .where((editor) => editor.focus.hasFocus),
        isEmpty,
      );
    },
  );

  testWidgets(
    'a click on the name of a Table opened by a row hit keeps the focus while its rows load',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      kit.fake.deferReads(BridgeQueryKind.rows);
      await open(tester);
      await type(tester, 'electric');
      await enter(tester);
      await tester.tap(find.byKey(const Key('table page name')));
      kit.workspace.dropPendingPlacements();
      await tester.pump();
      await releaseReads(tester);
      expect(
        tester
            .widget<TextField>(find.byKey(const Key('table page name')))
            .focusNode!
            .hasFocus,
        isTrue,
      );
    },
  );

  for (final delayed in [false, true]) {
    testWidgets(
      'reselecting a row hit ${delayed ? "during" : "after"} loading selects the cell without editing it',
      (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        if (delayed) kit.fake.deferReads(BridgeQueryKind.rows);
        for (var attempt = 0; attempt < 2; attempt++) {
          await open(tester);
          await type(tester, 'electric');
          await enter(tester);
        }
        if (delayed) await releaseReads(tester);
        final editor = find.byKey(const Key('cell editor'));
        expectNone(editor);
        await enter(tester);
        expectOne(
          find.descendant(of: editor, matching: find.text('Electricity')),
        );
      },
    );
  }

  testWidgets('a text hit whose Page is gone reveals nothing', (tester) async {
    final (area, other) = await pageWithTextHit(tester);
    await open(tester);
    await type(tester, 'alfa');
    await kit.workspace.apply(
      mutation(BridgeMutationKind.deletePage, page: other.id),
    );
    await kit.workspace.readPages(area);
    await enter(tester);
    expect(kit.workspace.reveal.value, isNull);
  });
}
