import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer.dart';
import 'package:liquid/src/agent/handoff_dialog.dart';
import 'package:liquid/src/agent/handoff_notice.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/handoff_model.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/unfinished_moves.dart';
import 'package:liquid/src/theme/theme.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _departed = BridgeHandoff(
  state: .departed,
  handoffId: 'handoff-1',
  environmentId: 'env-studio',
  label: 'Studio',
  threadId: 'thread-9',
);

UnfinishedMove _left({
  String thread = 'thread-1',
  String environment = 'env-studio',
  String arrivedAs = 'thread-9',
  String? agent = 'News bot',
  bool limited = false,
  bool trying = false,
  String label = 'Studio',
  String reason = 'Studio did not answer.',
}) => UnfinishedMove(
  thread: thread,
  environment: environment,
  label: label,
  arrivedAs: arrivedAs,
  agent: agent,
  limited: limited,
  reason: reason,
  trying: trying,
);

HandoffOption option(
  String environment,
  String label, {
  String? reason,
  bool needsProject = false,
  List<HandoffProject> choices = const [],
}) => HandoffOption(
  environmentId: environment,
  label: label,
  projectId: null,
  reason: reason,
  projectSelectionRequired: needsProject,
  projectChoices: choices,
);

void main() {
  testWidgets(
    'the dialog shows T3 reasons and waits for the project before moving',
    (tester) async {
      final source = FakeAgentHost()
        ..handoffOptionList = [
          option('env-studio', 'Studio'),
          option(
            'env-laptop',
            'Laptop',
            reason: 'Several projects there have this repository; pick one.',
            needsProject: true,
            choices: const [
              HandoffProject(
                id: 'project-acme',
                title: 'Acme',
                workspaceRoot: '/work/acme',
              ),
            ],
          ),
        ];
      final model = HandoffModel(
        source: source,
        root: acmeRoot,
        threadId: 'thread-1',
        sourceName: 'Mac',
        targetHost: (_) async => FakeAgentHost(),
      );
      await model.load();
      var started = '';
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Scaffold(
            body: HandoffDialog(
              model: model,
              onStarted: (label) => started = label,
              onFailed: (label, message) => started = '$label: $message',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Continue on another agent host'), findsOneWidget);
      expect(find.text('Move to Studio'), findsOneWidget);

      await tester.tap(find.text('Laptop'));
      await tester.pumpAndSettle();
      expect(find.text('Move to Laptop'), findsOneWidget);
      expect(
        find.text('Several projects there have this repository; pick one.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Move to Laptop'));
      await tester.pumpAndSettle();
      expect(
        source.calls,
        isNot(contains('handoff start thread-1 env-laptop null')),
      );

      await tester.tap(find.text('Acme · /work/acme'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move to Laptop'));
      await tester.pumpAndSettle();
      expect(started, 'Laptop');
      expect(
        source.calls,
        contains('handoff start thread-1 env-laptop project-acme'),
      );
    },
  );

  testWidgets(
    'the notice of a departed move says the copy is read-only and opens it',
    (tester) async {
      final state = SessionState(FakeAgentHost());
      addTearDown(state.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Scaffold(
            body: HandoffNotice(
              state: state,
              handoff: const BridgeHandoff(
                state: .departed,
                handoffId: 'handoff-1',
                environmentId: 'env-studio',
                label: 'Studio',
                projectId: null,
                acceptedAt: null,
                threadId: 'thread-9',
                lastError: null,
              ),
              onRetry: () {},
            ),
          ),
        ),
      );
      expect(find.text('This thread continues on Studio'), findsOneWidget);
      expect(find.text('This copy is read-only.'), findsOneWidget);
      expect(find.text('Open on Studio'), findsOneWidget);
    },
  );

  testWidgets('a thread whose agent stayed says why and tries again', (
    tester,
  ) async {
    readPlainMarkdown();
    final chat = await showChat(
      tester,
      prepare: (host) {
        host.session.current = snapshotOf(handoff: _departed);
        host.unfinishedMoveList = [_left()];
      },
    );
    expect(find.text('News bot could not move to Studio'), findsOneWidget);
    expect(find.text('Studio did not answer.'), findsOneWidget);
    expect(
      find.text('Its thread continues there without its memory and routines.'),
      findsOneWidget,
    );
    expect(find.text('Open on Studio'), findsOneWidget);
    final open = tester.element(find.text('Open on Studio'));
    expect(Focus.of(open).canRequestFocus, isTrue);
    expect(find.byType(Composer), findsNothing);

    chat.host.unfinishedMoveList = [_left(trying: true)];
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(chat.host.calls, contains('finish move thread-1'));
    expect(find.text('Moving News bot to Studio…'), findsOneWidget);
    expect(find.text('Studio did not answer.'), findsOneWidget);
    chat.host.calls.clear();
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(chat.host.calls, contains('finish move thread-1'));

    chat.host
      ..unfinishedMoveList = []
      ..announceAgentChange();
    await tester.pumpAndSettle();
    expect(find.text('This thread continues on Studio'), findsOneWidget);
  });

  test(
    'a middle host tells its own unfinished move before an earlier one',
    () async {
      const key = (environment: 'env-mini', thread: 'thread-7');
      final own = _left(thread: 'thread-7', agent: null, limited: true);
      final earlier = _left(environment: 'env-mini', arrivedAs: 'thread-7');
      final hosts = [('env-mac', earlier), ('env-mini', own)];
      for (final order in [hosts, hosts.reversed]) {
        final moves = UnfinishedMoves();
        for (final (environment, move) in order) {
          final host = FakeAgentHost()..unfinishedMoveList = [move];
          await moves.put(environment, host, environment);
        }
        expect(moves.of(key)?.move, own);
        moves.remove('env-mini');
        expect(moves.of(key)?.move, earlier);
        final set = _left(
          environment: 'env-mini',
          arrivedAs: 'thread-7',
          agent: null,
          limited: true,
        );
        final host = FakeAgentHost()..unfinishedMoveList = [set];
        await moves.put('env-mac', host, 'env-mac');
        expect(moves.of(key)?.move, set);
      }
    },
  );

  testWidgets('Try again asks the host the agent is still on', (tester) async {
    readPlainMarkdown();
    final mini = FakeAgentHost()
      ..environment = 'env-mini'
      ..unfinishedMoveList = [
        _left(
          thread: 'thread-7',
          environment: fakeEnvironment,
          arrivedAs: 'thread-1',
          limited: true,
        ),
      ];
    final chat = await showChat(tester);
    await chat.state.addHost('ws://mini:3774', mini);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Try again'));
    expect(mini.calls, contains('finish move thread-7'));
  });
}
