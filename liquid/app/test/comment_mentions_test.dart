import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'comments_kit.dart';
import 'fake_backend.dart';
import 'row_agents_kit.dart' show desk;

final _box = find.descendant(
  of: find.byKey(const Key('write comment')),
  matching: find.byType(TextField),
);

class _Asking() extends CommentKit {
  final host = FakeAgentHost()
    ..environment = desk
    ..agentList = [
      agentOf(
        'builder',
        title: 'Builder of exports',
        icon: '🔧',
        thread: 'home',
      ),
      agentOf('reviewer', thread: 'home-2'),
      agentOf('unnamed', named: false, thread: 'home-3'),
    ];
  late final SessionState session;

  late final ticket = pageOf('t1');

  Future<void> open(WidgetTester tester) async {
    session = SessionState(host);
    addTearDown(session.dispose);
    await showTickets(tester, session: session);
    core.onHost(desk);
    await session.agents.load();
    await openRow(tester, 't1');
  }

  Iterable<String> get startCalls => core.calls
      .map((call) => call.name)
      .where({'send_start', 'accept_mention'}.contains);

  List<BridgeStart> starts() => core.now((bridge) => bridge.starts());

  List<String> get sent => [
    for (final call in host.session.calls)
      if (call.startsWith('send ')) call,
  ];

  Future<void> say(WidgetTester tester, String text) async {
    await tester.enterText(_box, text);
    await tester.pump();
    await tester.sendKeyEvent(.escape);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }
}

Finder _asked(String agent) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith('asked agent-$agent '),
    _ => false,
  },
);

Finder _stateOf(String agent, String word) =>
    find.descendant(of: _asked(agent), matching: find.text(word));

void main() {
  testWidgets('@ offers the named agents of this computer and starts the one '
      'the comment names', (tester) async {
    final kit = _Asking();
    await kit.open(tester);
    await tester.enterText(_box, '@');
    await tester.pumpAndSettle();
    final menu = find.byType(MentionMenu);
    expect(menu, findsOneWidget);
    expect(find.text('unnamed'), findsNothing);
    await tester.enterText(_box, '@bui');
    await tester.pumpAndSettle();
    expect(find.text('reviewer'), findsNothing);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(menu, findsNothing);
    final written = tester.widget<TextField>(_box).controller!;
    expect(written.text, '@builder ');

    await kit.say(tester, '@builder fix the export');
    expect(kit.commentsOn(kit.ticket).single.text, '@builder fix the export');
    expect(kit.sent, hasLength(1));
    expect(kit.startCalls, ['send_start', 'accept_mention']);
    expect(_asked('builder'), findsOneWidget);
    expect(_asked('reviewer'), findsNothing);
  });

  testWidgets('a comment that names nobody, and an edited one, start nobody', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.open(tester);
    await kit.say(tester, 'mail me@builder about @builders');
    expect(kit.commentsOn(kit.ticket), hasLength(1));
    final id = kit.commentsOn(kit.ticket).single.id;
    await tester.tap(find.byKey(ValueKey('comment menu $id')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('edit comment')));
    await tester.pumpAndSettle();
    final edit = find.descendant(
      of: find.byKey(ValueKey('edit $id')),
      matching: find.byType(TextField),
    );
    await tester.enterText(edit, '@builder');
    await tester.pumpAndSettle();
    expect(find.byType(MentionMenu), findsNothing);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    expect(kit.commentsOn(kit.ticket).single.text, '@builder');
    expect(kit.sent, isEmpty);
    expect(kit.starts(), isEmpty);
  });

  testWidgets('the comment shows how far its agent is until it has answered', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.open(tester);
    await kit.say(tester, '@builder fix the export');
    final comment = kit.commentsOn(kit.ticket).single;
    final assignment = comment.asked.single.assignment;
    BridgeTurn turn(BridgeTurnStatus status) => turnOf(
      1,
      prompt: 'Comment\nAssignment: $assignment\n\nTask',
      status: status,
    );
    kit.host
      ..threadList = [threadOf('home', running: true)]
      ..session.turnList = [turn(.queued)];
    await kit.session.loadThreads();
    await tester.pumpAndSettle();
    expect(_stateOf('builder', 'Queued'), findsOneWidget);

    kit.host
      ..threadList = [threadOf('home')]
      ..session.turnList = [turn(.completed)];
    await kit.session.loadThreads();
    await tester.pumpAndSettle();
    expect(_stateOf('builder', 'Completed'), findsOneWidget);
    kit.byAgent(
      kit.ticket,
      'Done.',
      answers: comment.id,
      profile: 'agent-builder',
      host: desk,
      thread: 'home',
    );
    await tester.pumpAndSettle();
    expect(find.text('Done.'), findsOneWidget);
    expect(_asked('builder'), findsNothing);
  });

  testWidgets('an agent has the same face in its answer and where it is '
      'asked, and the robot stands only for one without a name', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.open(tester);
    await kit.say(tester, '@builder fix the export');
    final asked = kit.commentsOn(kit.ticket).single.id;
    final [byBuilder, byUnnamed] = [
      for (final agent in ['builder', 'unnamed'])
        kit.byAgent(
          kit.ticket,
          'From $agent',
          profile: 'agent-$agent',
          thread: 'by $agent',
        ),
    ];
    await tester.pumpAndSettle();
    AgentIcon faceIn(Finder within) => tester.widget<AgentIcon>(
      find.descendant(of: within, matching: find.byType(AgentIcon)),
    );
    final answer = find.byKey(ValueKey(byBuilder));
    final below = find.byKey(ValueKey('asked agent-builder $asked'));
    for (final face in [faceIn(answer), faceIn(below)]) {
      expect((face.title, face.icon), ('Builder of exports', '🔧'));
    }
    final robot = find.byIcon(LucideIcons.bot);
    expect(find.descendant(of: answer, matching: robot), findsNothing);
    expect(
      find.descendant(of: find.byKey(ValueKey(byUnnamed)), matching: robot),
      findsOneWidget,
    );
  });

  testWidgets('an agent that did not start says why and can be tried again', (
    tester,
  ) async {
    final kit = _Asking();
    await kit.open(tester);
    kit.host.agentList = [];
    await kit.say(tester, '@builder fix the export');
    expect(_stateOf('builder', 'Didn’t start'), findsOneWidget);
    expect(kit.sent, isEmpty);
    expect(
      kit.session.notice.value!.text,
      'builder was not asked: builder is no longer on This Mac.',
    );
    kit.host.agentList = [agentOf('builder', thread: 'home')];
    await tester.tap(_asked('builder'));
    await tester.pumpAndSettle();
    expect(find.text('Remove from row'), findsNothing);
    await tester.tap(find.text('Try again').last);
    await tester.pumpAndSettle();
    expect(kit.sent, hasLength(1));
    expect(kit.starts(), isEmpty);
  });
}
