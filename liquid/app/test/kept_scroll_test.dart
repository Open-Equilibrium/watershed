import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();
  setUp(readPlainMarkdown);

  testWidgets('the active Page returns at its reading position after restart', (
    tester,
  ) async {
    final core = CoreWorkspace();
    Future<WorkspaceState> open() async {
      final state = WorkspaceState(core.bridge);
      state.open.value = await state.start();
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: AgentShell(workspace: state),
        ),
      );
      await tester.pumpAndSettle();
      return state;
    }

    final first = await open();
    final page = first.open.value!.page;
    await first.apply(
      mutation(
        .addSection,
        page: page,
        text: List.filled(80, 'Line').join('\n'),
      ),
    );
    await tester.pumpAndSettle();
    ScrollPosition position() => tester
        .stateList<ScrollableState>(
          inside(find.byType(WorkspacePage), find.byType(Scrollable)),
        )
        .map((s) => s.position)
        .firstWhere((p) => p.maxScrollExtent > 300);
    position().jumpTo(300);
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    var closed = false;
    first.dispose().whenComplete(() => closed = true).ignore();
    await answer(tester, "Closing", () => closed);
    core.reopen();
    final again = await open();
    addTearDown(again.dispose);
    expect(again.open.value?.page, page);
    expect(position().pixels, closeTo(300, 1));
  });

  FakeSession talk(String title, int messages) => FakeSession()
    ..sessionTitle = title
    ..current = snapshotOf(
      transcript: [
        for (var at = 1; at <= messages; at++) userMessage(at, '$title $at'),
      ],
    );

  testWidgets('a tab keeps its place in a thread that grew meanwhile', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Long')];
    host.sessions['thread-1'] = talk('Message', 60);
    final session = SessionState(host);
    addTearDown(session.dispose);
    await tester.pump();
    await session.loadStart();
    await kit.show(tester, const [], session: session);
    final workspace = kit.workspace;
    final area = workspace.areas.value.first.id;
    final [first, other] = [newId(), newId()];
    for (final id in [first, other]) {
      await workspace.apply(
        mutation(.createPage, area: area, text: id, id: id),
      );
    }
    workspace.open.value = OpenPage(area, first);
    await tester.pumpAndSettle();
    Future<void> showThread() async {
      session.showThread!();
      await session.openListed(session.recent.value.single);
      await tester.pumpAndSettle();
    }

    workspace.openAside!(() => workspace.open.value = OpenPage(area, other));
    await tester.pumpAndSettle();
    await showThread();
    tester
        .state<ScrollableState>(
          inside(find.byType(HeldList), find.byType(Scrollable)).first,
        )
        .position
        .jumpTo(900);
    await tester.pumpAndSettle();
    final read = [for (var at = 1; at <= 60; at++) find.text('Message $at')]
        .firstWhere((text) {
          if (text.evaluate().isEmpty) return false;
          final top = tester.getTopLeft(text).dy;
          return top > 300 && top < 600;
        });
    final top = tester.getTopLeft(read).dy;

    workspace.open.value = OpenPage(area, first);
    await tester.pumpAndSettle();
    host.sessions['thread-1'] = talk('Message', 75);
    await showThread();
    expect(tester.getTopLeft(read).dy, moreOrLessEquals(top, epsilon: 2));
  });
}
