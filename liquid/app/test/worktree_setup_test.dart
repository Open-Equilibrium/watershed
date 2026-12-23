import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/worktree_setup.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeSetupStage _stage(
  BridgeSetupStageKind kind,
  BridgeSetupStatus status, {
  int? percent,
  String? detail,
  List<String> tail = const [],
}) => BridgeSetupStage(
  kind: kind,
  status: status,
  startedMs: status == BridgeSetupStatus.pending ? null : 1000,
  endedMs: status == BridgeSetupStatus.done ? 3500 : null,
  percent: percent,
  detail: detail,
  tail: tail,
);

BridgeThreadActivity _setup(
  BridgeSetupPhase phase,
  List<BridgeSetupStage> stages, {
  bool handedOff = false,
  String? error,
}) => BridgeThreadActivity(
  background: const [],
  setup: BridgeWorktreeSetup(
    phase: phase,
    startedMs: 1000,
    endedMs: phase == BridgeSetupPhase.running ? null : 61000,
    branch: 't3/fix-login',
    base: 'origin/main',
    worktree: '/work/fix-login',
    script: const BridgeSetupScript(
      name: 'Install',
      command: 'npm ci',
      terminal: 'setup-install',
    ),
    stages: stages,
    error: error,
    handedOff: handedOff,
  ),
);

final _checkingOut = [
  _stage(BridgeSetupStageKind.fetch, BridgeSetupStatus.done),
  _stage(BridgeSetupStageKind.checkout, BridgeSetupStatus.running, percent: 42),
  _stage(BridgeSetupStageKind.submodules, BridgeSetupStatus.skipped),
  _stage(BridgeSetupStageKind.script, BridgeSetupStatus.pending),
  _stage(BridgeSetupStageKind.agent, BridgeSetupStatus.pending),
];

List<BridgeSetupStage> _script(BridgeSetupStatus status, List<String> tail) => [
  _stage(BridgeSetupStageKind.checkout, BridgeSetupStatus.done),
  _stage(BridgeSetupStageKind.script, status, tail: tail),
  _stage(BridgeSetupStageKind.agent, BridgeSetupStatus.done),
];

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, {
    bool running = false,
    bool replied = false,
    Size size = const Size(1600, 900),
  }) => showChat(
    tester,
    size: size,
    transcript: [
      userMessage(1, 'Fix the login'),
      if (replied) reply(1, 'Done.'),
    ],
    turns: [if (running) runningTurn(1)],
  );

  testWidgets('the steps of a new worktree show their progress, their details '
      'and can be cancelled', (tester) async {
    final chat = await show(tester);
    await chat.setActivity(_setup(BridgeSetupPhase.running, _checkingOut));
    expectOne(find.text('Setting up worktree…'));
    for (final shown in [
      'Fetch base branch',
      '2.5s',
      'Check out files',
      '42%',
      'Init submodules',
      'skipped',
      'Install',
      'Start agent',
    ]) {
      expectOne(find.text(shown));
    }
    expectNone(find.text('Open terminal'));
    expectNone(find.text('/work/fix-login'));

    await tester.tap(find.text('Details'));
    await tester.pump();
    for (final shown in [
      't3/fix-login',
      'origin/main',
      '/work/fix-login',
      'npm ci',
    ]) {
      expectOne(find.text(shown));
    }

    await tester.tap(find.text('Cancel'));
    await tester.pump();
    expect(chat.actions, contains('cancelSetup'));
  });

  testWidgets(
    'a failed setup says why and keeps the last lines of its script',
    (tester) async {
      final chat = await show(tester);
      await chat.setActivity(
        _setup(BridgeSetupPhase.failed, [
          _stage(
            BridgeSetupStageKind.script,
            BridgeSetupStatus.failed,
            tail: ['one', 'two', 'three', 'four', 'npm failed'],
          ),
        ], error: 'The setup script exited with 1.'),
      );
      expectOne(find.text('Worktree setup failed'));
      expectOne(find.text('The setup script exited with 1.'));
      expectOne(find.text('npm failed'));
      expectNone(find.text('one'));
      expectNone(find.text('Cancel'));
    },
  );

  testWidgets('while the agent already works, the setup waits behind a button '
      'and opens its terminal', (tester) async {
    final chat = await show(tester, running: true);
    await chat.setActivity(
      _setup(
        BridgeSetupPhase.running,
        _script(BridgeSetupStatus.running, ['added 12 packages']),
        handedOff: true,
      ),
    );
    expectNone(find.byType(WorktreeSetupCard));
    await tester.tap(find.text('Background setup'));
    await tester.pump();
    expectOne(find.text('added 12 packages'));
    expectNone(find.text('Cancel'));

    await tester.tap(find.text('Open terminal'));
    await tester.pump();
    await tester.pump();
    expectNone(find.byType(WorktreeSetupCard));
    expect(chat.actions, contains(startsWith('terminal open setup-install')));
  });

  testWidgets('a script that failed behind the agent’s back is one line after '
      'the first message', (tester) async {
    final chat = await show(tester, replied: true);
    await chat.setActivity(
      _setup(
        BridgeSetupPhase.done,
        _script(BridgeSetupStatus.failed, ['npm failed']),
        handedOff: true,
      ),
    );
    final line = find.text('Worktree ready, setup script failed');
    expectOne(line);
    expectNone(find.text('npm failed'));
    final top = tester.getTopLeft(line).dy;
    expect(top, greaterThan(tester.getTopLeft(find.text('Fix the login')).dy));
    expect(top, lessThan(tester.getTopLeft(find.text('Done.')).dy));
  });

  testWidgets('the card fits a narrow thread', (tester) async {
    final chat = await show(tester, size: const Size(700, 700));
    await chat.setActivity(_setup(BridgeSetupPhase.running, _checkingOut));
    expectOne(find.text('Check out files'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a setup that failed or was stopped runs again on Retry, once at '
      'a time, and other failures offer none', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        for (final turn in [1, 2, 3, 4]) ...[
          userMessage(turn, 'Try $turn'),
          chatItem(
            item(
              turn * 10 + 5,
              turn.isOdd ? BridgeItemKind.error : BridgeItemKind.event,
              ended: true,
              event: turn.isOdd
                  ? null
                  : const BridgeChatEvent(
                      kind: BridgeChatEventKind.interrupted,
                      state: BridgeChatEventState.completed,
                      from: [],
                    ),
            ),
            turn,
            turn.isOdd ? 'Failed $turn' : '',
          ),
        ],
      ],
      turns: [
        for (final turn in [1, 2, 3, 4])
          turnOf(turn, status: BridgeTurnStatus.aborted, retryable: turn < 3),
      ],
    );
    final retry = find.text('Retry');
    expect(retry, findsNWidgets(2));
    final failed = find.widgetWithText(SecondaryButton, 'Retry');
    final stopped = find.widgetWithText(GhostButton, 'Retry');
    List<String> retried() => [
      for (final call in chat.actions)
        if (call.startsWith('retry setup')) call,
    ];

    final held = chat.session.gates['retry setup'] = Completer<void>();
    await tester.ensureVisible(failed);
    await tap(tester, failed);
    await tap(tester, failed);
    expect(retried(), ['retry setup 1']);
    held.complete();
    await tester.pumpAndSettle();
    await tap(tester, failed);
    await tester.ensureVisible(stopped);
    await tap(tester, stopped);
    expect(retried(), ['retry setup 1', 'retry setup 1', 'retry setup 2']);

    await chat.setTurns([
      for (final turn in [1, 2, 3, 4])
        turnOf(turn, status: BridgeTurnStatus.aborted),
    ]);
    await tester.pumpAndSettle();
    expectNone(retry);
  });
}
