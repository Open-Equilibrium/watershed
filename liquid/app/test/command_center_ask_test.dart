import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/explorer.dart' show untitled;

import 'fake_backend.dart';
import 'page_kit.dart';

void main() {
  Finder bar() => find.byKey(const Key('command center'));

  Finder inBar(String text) =>
      find.descendant(of: bar(), matching: find.text(text));

  String composerText(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const Key('composer')))
      .controller!
      .text;

  Future<(PageKit, SessionState, FakeAgentHost)> show(
    WidgetTester tester, {
    List<BridgeTranscriptItem> transcript = const [],
    List<BridgeAgent>? agents,
    String title = 'Habits',
  }) async {
    final kit = PageKit();
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Plan')]
      ..agentList = agents ?? [agentOf('Muse', thread: 'thread-muse')];
    host.session.current = snapshotOf(transcript: transcript);
    final session = SessionState(host);
    await session.loadStart();
    await session.agents.load();
    await session.openThread('thread-1', root: acmeRoot);
    await kit.show(
      tester,
      const [],
      fresh: true,
      session: session,
      before: () {
        kit.fake.areas.add(const BridgeArea(id: 'a1', name: 'Home'));
        kit.fake.pages['a1'] = [
          BridgePage(
            id: 'p1',
            title: title,
            icon: '',
            template: false,
            protected: false,
          ),
        ];
      },
    );
    return (kit, session, host);
  }

  Future<void> ask(WidgetTester tester, PageKit kit, String typed) async {
    kit.workspace.openPageById('p1');
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.descendant(of: bar(), matching: find.byType(TextField)),
      typed,
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a question after > asks Tide about the open Page in a new '
      'thread', (tester) async {
    final (kit, session, _) = await show(tester);
    await ask(tester, kit, '>what is overdue');

    expect(inBar('Ask Tide'), findsOneWidget);
    expect(inBar('Ask Muse'), findsOneWidget);
    expect(inBar('“what is overdue” · about Habits'), findsNWidgets(2));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('project no project')));
    await tester.pumpAndSettle();

    expect(session.thread.builtIn, isTrue);
    expect(session.thread.session, isNull);
    expect(composerText(tester), '[Habits](liquid://page/p1) what is overdue');
  });

  testWidgets('Ask with a persistent agent opens its thread with the Page '
      'linked', (tester) async {
    final (kit, _, host) = await show(tester);
    await ask(tester, kit, '>ask mu');

    expect(inBar('Ask Tide'), findsNothing);
    expect(inBar('about Habits'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(host.calls.last, 'open thread-muse');
    expect(composerText(tester), '[Habits](liquid://page/p1) ');
    expect(bar(), findsNothing);
  });

  testWidgets('an Ask switches to its agent thread on the click, before the '
      'thread opens', (tester) async {
    final (kit, session, host) = await show(tester);
    host.hold = Completer<void>();
    await ask(tester, kit, '>ask mu');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(bar(), findsNothing);
    expect(session.open.value.thread, 'thread-muse');
    expect(session.composerDrafts.composer.text, '[Habits](liquid://page/p1) ');

    host.hold!.complete();
    await tester.pumpAndSettle();
    expect(session.thread.session?.id, 'thread-muse');
    expect(composerText(tester), '[Habits](liquid://page/p1) ');
  });

  testWidgets(
    'an Ask that opens an agent thread focuses its composer after the '
    'Command Center closes',
    (tester) async {
      final (kit, _, _) = await show(tester);
      await ask(tester, kit, '>ask mu');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(bar(), findsNothing);
      expect(
        tester
            .widget<TextField>(find.byKey(const Key('composer')))
            .focusNode!
            .hasFocus,
        isTrue,
      );
    },
  );

  testWidgets(
    'a Command Center question to an agent keeps the draft that agent has '
    'and the Page link',
    (tester) async {
      final (kit, session, _) = await show(tester);
      await session.openThread('thread-muse', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const Key('composer')),
        'Draft for Muse.',
      );
      await tester.pumpAndSettle();
      await session.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('composer')), 'Plan notes.');
      await tester.pumpAndSettle();

      await ask(tester, kit, '>ask mu');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(
        composerText(tester),
        '[Habits](liquid://page/p1) \n\nDraft for Muse.',
      );
    },
  );

  testWidgets('agents that share a display name are told apart by their '
      'slugs', (tester) async {
    final (kit, _, _) = await show(
      tester,
      agents: [
        agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
        agentOf('release-bot', title: 'Avalon', thread: 'thread-2'),
      ],
    );
    await ask(tester, kit, '>ask avalon');

    expect(inBar('Ask Avalon'), findsNWidgets(2));
    expect(inBar('news-bot · about Habits'), findsOneWidget);
    expect(inBar('release-bot · about Habits'), findsOneWidget);
  });

  testWidgets('an agent renamed for display is still asked by its slug', (
    tester,
  ) async {
    final (kit, _, _) = await show(
      tester,
      agents: [agentOf('news-bot', title: 'Avalon', thread: 'thread-1')],
    );
    await ask(tester, kit, '>ask news-bot');

    expect(inBar('Ask Avalon'), findsOneWidget);
    expect(inBar('Ask Tide'), findsNothing);
    expect(inBar('news-bot · about Habits'), findsOneWidget);
  });

  testWidgets('a question that is part of an agent’s name stays the question', (
    tester,
  ) async {
    final (kit, _, _) = await show(tester);
    await ask(tester, kit, '>ai');

    expect(inBar('“ai” · about Habits'), findsNWidgets(2));
  });

  testWidgets('an agent thread that fails to open keeps the Ask in its draft '
      'and opens with it again', (tester) async {
    final (kit, session, host) = await show(tester);
    host.openError = 'the host is busy';
    await ask(tester, kit, '>ask mu');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    host.openError = null;
    await session.openThread('thread-muse', root: acmeRoot);
    await tester.pumpAndSettle();
    expect(composerText(tester), '[Habits](liquid://page/p1) ');
  });

  testWidgets(
    'a Command Center question whose agent thread does not open closes '
    'the bar and reports the error',
    (tester) async {
      final (kit, session, host) = await show(tester);
      host.openError = 'the host is busy';
      await ask(tester, kit, '>ask mu');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(bar(), findsNothing);
      expect(session.open.value.thread, 'thread-muse');
      expect(session.notice.value?.text, contains('the host is busy'));
    },
  );

  testWidgets(
    'a Command Center question whose agent host is lost closes the bar '
    'and reports the error',
    (tester) async {
      final (kit, session, host) = await show(tester);
      session.failHost(null, 'the host is offline');
      await ask(tester, kit, '>ask mu');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(bar(), findsNothing);
      expect(session.open.value.thread, 'thread-1');
      expect(
        session.notice.value?.text,
        'Could not open the thread: Bad state: the host is offline',
      );
      expect(host.calls, isNot(contains('open thread-muse')));
    },
  );

  testWidgets(
    'a Command Center question does not show when the same thread opens '
    'on another environment',
    (tester) async {
      final (kit, session, host) = await show(tester);
      host.openError = 'the host is busy';
      await ask(tester, kit, '>ask mu');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      host
        ..openError = null
        ..environment = 'env-other';
      await session.addHost(null, host);
      await session.openThread('thread-muse', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(session.composerDrafts.composer.text, isEmpty);
    },
  );

  testWidgets('@ lists only agents and agent threads, and ⏎ opens the '
      'agent thread with no draft', (tester) async {
    final (kit, _, host) = await show(tester);
    Future<void> retype(String typed) async {
      await tester.enterText(
        find.descendant(of: bar(), matching: find.byType(TextField)),
        typed,
      );
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await ask(tester, kit, '@');
    expect(inBar('Tide'), findsOneWidget);
    expect(inBar('Muse'), findsOneWidget);
    expect(inBar('Plan'), findsOneWidget);
    expect(inBar('Recent'), findsNothing);
    expect(inBar('Settings'), findsNothing);

    await retype('@hab');
    expect(inBar('Habits'), findsNothing);

    await retype('@pl');
    expect(inBar('Plan'), findsOneWidget);
    expect(inBar('Muse'), findsNothing);

    await retype('@mu');
    expect(inBar('Muse'), findsOneWidget);
    expect(inBar('Tide'), findsNothing);
    expect(inBar('Plan'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(bar(), findsNothing);
    expect(host.calls.last, 'open thread-muse');
    expect(composerText(tester), isEmpty);
  });

  testWidgets('a Page link in a sent message shows as the Page and opens it', (
    tester,
  ) async {
    final (kit, _, _) = await show(
      tester,
      transcript: [
        userMessage(1, '[Habits](liquid://page/p1) what is overdue'),
      ],
    );

    final message = find.text('Habits what is overdue', findRichText: true);
    expect(message, findsOneWidget);
    expect(find.textContaining('liquid://', findRichText: true), findsNothing);
    await tester.tapAt(tester.getTopLeft(message) + const Offset(4, 8));
    await tester.pumpAndSettle();

    expect(kit.workspace.open.value?.page, 'p1');
  });

  testWidgets('New App… in the App picker starts a Tide thread with the '
      'Page linked and the draft unsent', (tester) async {
    final (kit, session, _) = await show(tester);
    await ask(tester, kit, '/app');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('new app')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('project no project')));
    await tester.pumpAndSettle();

    expect(session.thread.builtIn, isTrue);
    expect(
      composerText(tester),
      '[Habits](liquid://page/p1) Build an App here: ',
    );
  });

  testWidgets(
    'New App… for a Page whose title is only brackets labels the link '
    'with the untitled name',
    (tester) async {
      final (kit, _, _) = await show(tester, title: '[]');
      await ask(tester, kit, '/app');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('new app')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('project no project')));
      await tester.pumpAndSettle();

      expect(
        composerText(tester),
        '[$untitled](liquid://page/p1) Build an App here: ',
      );
    },
  );

  testWidgets('⏎ on a search that matches Apps adds the first matching App, '
      'not New App…', (tester) async {
    final (kit, session, _) = await show(tester);
    kit.fake.apps.addAll(const [
      BridgeAppEntry(id: 'app-notes', page: 'p1', name: 'Notes'),
      BridgeAppEntry(id: 'app-notebook', page: 'p1', name: 'Notebook'),
    ]);
    kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.apps));
    await ask(tester, kit, '/app');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('app search')), 'note');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(session.thread.builtIn, isFalse);
    expect(
      kit.applied(BridgeMutationKind.addAppView).single.block,
      'app-notes',
    );
  });
}
