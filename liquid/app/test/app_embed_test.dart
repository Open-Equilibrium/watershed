import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'page_kit.dart';

const _draft = BridgeAppDraft(
  files: [BridgeAppFile(path: 'ui.tsx', text: 'New line\n')],
  check: 'built, 2 clicks passed on test data',
  author: BridgeActor(kind: BridgeActorKind.agent, id: 'liquid-ai'),
  changes: [],
  connections: [],
);

void main() {
  setUp(() => ChatMarkdown.read = (text) => plainMarkdown(text, true));

  Future<PageKit> show(
    WidgetTester tester,
    String text, {
    bool sent = false,
  }) async {
    final kit = PageKit();
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Habits')];
    host.session.current = snapshotOf(
      transcript: [sent ? userMessage(1, text) : reply(1, text)],
    );
    final session = SessionState(host);
    await session.loadStart();
    await session.openThread('thread-1', root: acmeRoot);
    await kit.show(
      tester,
      const [],
      fresh: true,
      session: session,
      before: () {
        kit.fake.areas.add(const BridgeArea(id: 'a1', name: 'Home'));
        kit.fake.pages['a1'] = [
          const BridgePage(
            id: 'p1',
            title: 'Habits page',
            icon: '',
            template: false,
            protected: false,
          ),
        ];
        kit.fake.apps.add(
          const BridgeAppEntry(id: 'app1', page: 'p1', name: 'Habits'),
        );
        kit.fake.appSummaries['app1'] = const BridgeApp(
          actions: [],
          connections: [],
          draft: _draft,
          versions: [],
        );
        kit.fake.sourceList['a1'] = const [
          BridgeSource(
            id: 's1',
            name: 'watershed',
            kind: BridgeSourceKind.repository,
            repository: BridgeSourceRepository(
              owner: 'Open-Equilibrium',
              name: 'watershed',
            ),
            protected: false,
          ),
        ];
      },
    );
    return kit;
  }

  testWidgets('an agent’s reply shows a linked App live with its draft to '
      'review, and Review opens it', (tester) async {
    final kit = await show(
      tester,
      'I built the habit tracker.\n'
      '[Habits](liquid://page/p1/app1)\n'
      '[Notes](liquid://page/p1/note1)',
    );

    final embed = find.byKey(const ValueKey('app embed app1'));
    expect(find.text('I built the habit tracker.'), findsOneWidget);
    expect(
      find.descendant(of: embed, matching: find.text('Habits')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: embed, matching: find.text('· Habits page')),
      findsOneWidget,
    );
    expect(kit.fake.openedViews, [('p1', 'app1')]);
    expect(find.text('Draft to review'), findsOneWidget);
    expect(
      find.text('Notes', findRichText: true),
      findsOneWidget,
      reason: 'not an App: a link',
    );

    await tester.tap(find.byKey(const ValueKey('app embed open app1')));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.app, 'app1');
    expect(kit.workspace.open.value?.review, isTrue);
  });

  testWidgets('a linked App shows once the App list has it and turns back '
      'into a link when it is deleted', (tester) async {
    final kit = await show(tester, '[Budget](liquid://page/p1/app2)');
    final embed = find.byKey(const ValueKey('app embed app2'));
    expect(embed, findsNothing);
    expect(find.text('Budget', findRichText: true), findsOneWidget);

    kit.fake.apps.add(
      const BridgeAppEntry(id: 'app2', page: 'p1', name: 'Budget'),
    );
    kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.apps));
    await tester.pumpAndSettle();
    expect(embed, findsOneWidget);

    kit.fake.apps.removeWhere((app) => app.id == 'app2');
    kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.apps));
    await tester.pumpAndSettle();
    expect(embed, findsNothing);
    expect(find.text('Budget', findRichText: true), findsOneWidget);
  });

  testWidgets('a reply’s link to a Page opens the Page', (tester) async {
    final kit = await show(tester, '[the habits](liquid://page/p1)');

    final link = find.text('the habits', findRichText: true);
    await tester.tapAt(tester.getTopLeft(link) + const Offset(4, 6));
    await tester.pumpAndSettle();

    expect(kit.workspace.open.value?.page, 'p1');
    expect(kit.workspace.open.value?.app, isNull);
  });

  testWidgets('an App’s frame names an untitled Page and keeps Open at its '
      'right edge', (tester) async {
    final kit = await show(tester, '[Habits](liquid://page/p1/app1)');
    await kit.workspace.rename('p1', '');
    await tester.pumpAndSettle();

    final embed = find.byKey(const ValueKey('app embed app1'));
    expect(
      find.descendant(of: embed, matching: find.text('· Untitled')),
      findsOneWidget,
    );
    final open = find.byKey(const ValueKey('app embed open app1'));
    expect(
      tester.getRect(embed).right - tester.getRect(open).right,
      lessThan(WsMetrics.space3),
    );
  });

  for (final sent in [false, true]) {
    testWidgets('a ${sent ? 'sent message' : 'reply'}’s link to a View tab '
        'opens that Source list on the tab', (tester) async {
      final kit = await show(
        tester,
        '[Reviewing](liquid://source/s1/pulls/reviewing)',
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

      final open = kit.workspace.open.value;
      expect(
        (open?.source, open?.list, open?.tab),
        ('s1', BridgeSourceList.pullRequests, 'reviewing'),
      );
    });
  }
}
