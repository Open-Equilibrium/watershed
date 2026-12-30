import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();
  setUp(readPlainMarkdown);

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
