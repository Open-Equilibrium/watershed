import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'repository_kit.dart';
import 'seam_kit.dart';
import 'shared_state.dart';

void main() {
  setUp(() {
    giveBackAfterTest();
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  late CoreRepository core;
  late String page;
  late String habits;

  setUp(() {
    core = CoreRepository();
    BridgeApplied change(BridgeMutation mutation) =>
        core.now((bridge) => bridge.apply(mutation: mutation));
    page = change(mutation(.createPage, area: core.area, text: 'Habits page'))
        .page!;
    final view = core.addApp(page, 'Habits');
    habits = core.viewsOf(page).firstWhere((known) => known.id == view).block;
    core.person({
      'SetAppDraftFile': {
        'page': page,
        'block': habits,
        'path': 'notes.ts',
        'text': 'export const drafted = true;',
      },
    });
  });

  Future<WorkspaceState> show(
    WidgetTester tester,
    String text, {
    bool sent = false,
  }) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Habits')];
    host.session.current = snapshotOf(
      transcript: [sent ? userMessage(1, text) : reply(1, text)],
    );
    final session = SessionState(host);
    await session.loadStart();
    await session.openThread('thread-1', root: acmeRoot);
    final workspace = WorkspaceState(core.bridge);
    await workspace.start(show: false);
    await sizeWindow(tester, const Size(1400, 900));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: AgentShell(state: session, workspace: workspace),
      ),
    );
    await tester.pumpAndSettle();
    addTearDown(workspace.dispose);
    return workspace;
  }

  testWidgets('an agent’s reply shows a linked App live with its draft to '
      'review, and Review opens it', (tester) async {
    final workspace = await show(
      tester,
      'I built the habit tracker.\n'
      '[Habits](liquid://page/$page/$habits)\n'
      '[Notes](liquid://page/$page/note1)',
    );

    final embed = find.byKey(ValueKey('app embed $habits'));
    expect(find.text('I built the habit tracker.'), findsOneWidget);
    expect(
      find.descendant(of: embed, matching: find.text('Habits')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: embed, matching: find.text('· Habits page')),
      findsOneWidget,
    );
    await core.shows(
      tester,
      find.descendant(of: embed, matching: find.bySemanticsLabel('Ready')),
    );
    expect(find.text('Draft to review'), findsOneWidget);
    expect(
      find.text('Notes', findRichText: true),
      findsOneWidget,
      reason: 'not an App: a link',
    );

    await tester.tap(find.byKey(ValueKey('app embed open $habits')));
    await tester.pumpAndSettle();
    expect(workspace.open.value?.app, habits);
    expect(workspace.open.value?.review, isTrue);
  });

  testWidgets('a linked App carries the Light seam while its draft waits and '
      'a neutral frame once it is applied', (tester) async {
    core.person({
      'DiscardAppDraft': {'page': page, 'block': habits},
    });
    core
      ..allowAgent()
      ..agent('app draft write', {
        'app': habits,
        'path': 'notes.ts',
        'text': 'export const drafted = true;',
      });
    await show(tester, '[Habits](liquid://page/$page/$habits)');
    final embed = find.byKey(ValueKey('app embed $habits'));
    Color frame() =>
        ((tester.widget<Container>(embed).decoration! as BoxDecoration).border!
                as Border)
            .top
            .color;
    expect(seamOver(embed), findsOneWidget);
    expect(frame().a, 0);
    expect(
      tester.getRect(find.byKey(ValueKey('app embed open $habits'))).right,
      moreOrLessEquals(tester.getRect(embed).right - 5, epsilon: 1),
    );

    core.person({
      'DiscardAppDraft': {'page': page, 'block': habits},
    });
    await tester.pumpAndSettle();
    expect(seamOver(embed), findsNothing);
    expect(frame(), tester.element(embed).ws.border);
  });

  testWidgets('a linked App shows once the App list has it and turns back '
      'into a link when it is deleted', (tester) async {
    final view = core.addApp(page, 'Budget');
    final budget = core
        .viewsOf(page)
        .firstWhere((known) => known.id == view)
        .block;
    final [added, ...] = core.entries();
    void revert(String action) =>
        core.now((bridge) => bridge.revert(actions: [action]));
    revert(added.actions.single);
    await show(tester, '[Budget](liquid://page/$page/$budget)');
    final embed = find.byKey(ValueKey('app embed $budget'));
    expect(embed, findsNothing);
    expect(find.text('Budget', findRichText: true), findsOneWidget);

    final [reverted, ...] = core.entries();
    revert(reverted.actions.single);
    await tester.pumpAndSettle();
    expect(embed, findsOneWidget);

    core.person({
      'RemoveView': {'page': page, 'view': view},
    });
    await tester.pumpAndSettle();
    expect(embed, findsNothing);
    expect(find.text('Budget', findRichText: true), findsOneWidget);
  });

  testWidgets('a reply’s link to a Page opens the Page', (tester) async {
    final workspace = await show(tester, '[the habits](liquid://page/$page)');

    final link = find.text('the habits', findRichText: true);
    await tester.tapAt(tester.getTopLeft(link) + const Offset(4, 6));
    await tester.pumpAndSettle();

    expect(workspace.open.value?.page, page);
    expect(workspace.open.value?.app, isNull);
  });

  for (final sent in [false, true]) {
    testWidgets('a ${sent ? 'sent message' : 'reply'}’s link to a View tab '
        'opens that Source list on the tab', (tester) async {
      final workspace = await show(
        tester,
        '[Reviewing](liquid://source/${core.source}/pulls/'
        '${core.tab('Reviewing')})',
        sent: sent,
      );

      final link = find.text('Reviewing', findRichText: true);
      expect(link, findsOneWidget);
      expect(
        find.textContaining('liquid://', findRichText: true),
        findsNothing,
      );
      await tester.tapAt(tester.getTopLeft(link) + const Offset(4, 6));
      await tester.pumpAndSettle();

      final open = workspace.open.value;
      expect(
        (open?.source, open?.list, open?.tab),
        (core.source, BridgeSourceList.pullRequests, core.tab('Reviewing')),
      );
    });
  }
}
