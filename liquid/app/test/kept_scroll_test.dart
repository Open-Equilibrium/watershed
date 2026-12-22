import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  setUp(readPlainMarkdown);

  FakeSession talk(String title, int messages) => FakeSession()
    ..sessionTitle = title
    ..current = snapshotOf(
      transcript: [
        for (var at = 1; at <= messages; at++) userMessage(at, '$title $at'),
      ],
    );

  testWidgets('each tab keeps its scroll place, also when a thread grew '
      'meanwhile', (tester) async {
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
    for (final (id, lines) in [('long', 200), ('short', 1)]) {
      await workspace.apply(
        mutation(BridgeMutationKind.createPage, area: area, text: id, id: id),
      );
      await workspace.apply(
        mutation(
          BridgeMutationKind.addSection,
          page: id,
          text: [for (var at = 0; at < lines; at++) 'Line $at'].join('\n'),
        ),
      );
    }
    await tester.pumpAndSettle();
    ScrollPosition position(Finder list) =>
        tester.state<ScrollableState>(list).position;
    Finder inPage() => find.descendant(
      of: find.byType(WorkspacePage),
      matching: find.byType(Scrollable),
    );
    Finder inChat() => find.descendant(
      of: find.byType(HeldList),
      matching: find.byType(Scrollable),
    );

    workspace.open.value = OpenPage(area, 'long');
    await tester.pumpAndSettle();
    position(inPage().first).jumpTo(1200);
    await tester.pumpAndSettle();
    workspace.openAside!(() => workspace.open.value = OpenPage(area, 'short'));
    await tester.pumpAndSettle();
    session.showThread!();
    await session.openListed(session.recent.value.single);
    await tester.pumpAndSettle();
    position(inChat().first).jumpTo(900);
    await tester.pumpAndSettle();
    final read = [for (var at = 1; at <= 60; at++) find.text('Message $at')]
        .firstWhere((text) {
          if (text.evaluate().isEmpty) return false;
          final top = tester.getTopLeft(text).dy;
          return top > 300 && top < 600;
        });
    final top = tester.getTopLeft(read).dy;

    workspace.open.value = OpenPage(area, 'long');
    await tester.pumpAndSettle();
    expect(position(inPage().first).pixels, 1200);

    host.sessions['thread-1'] = talk('Message', 75);
    session.showThread!();
    await session.openListed(session.recent.value.single);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(read).dy, moreOrLessEquals(top, epsilon: 2));
  });
}
