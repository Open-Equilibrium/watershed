import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer.dart';
import 'package:liquid/src/agent/handoff_dialog.dart';
import 'package:liquid/src/agent/handoff_notice.dart';
import 'package:liquid/src/agent/unfinished_move_notice.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/agent_host_set.dart';
import 'package:liquid/src/session/handoff_model.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/unfinished_moves.dart';
import 'package:liquid/src/theme/theme.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';

const _departed = BridgeHandoff(
  state: .departed,
  handoffId: 'handoff-1',
  environmentId: 'env-studio',
  label: 'Studio',
  threadId: 'thread-9',
);

BridgeUnfinishedMove _left({
  String thread = 'thread-1',
  String environment = 'env-studio',
  String arrivedAs = 'thread-9',
  String? agent = 'News bot',
  bool limited = false,
  bool trying = false,
  String label = 'Studio',
  String reason = 'Studio did not answer.',
}) => BridgeUnfinishedMove(
  thread: thread,
  environment: environment,
  label: label,
  arrivedAs: arrivedAs,
  agent: agent,
  limited: limited,
  reason: reason,
  trying: trying,
);

BridgeHandoffOption option(
  String environment,
  String label, {
  String? reason,
  bool needsProject = false,
  List<BridgeProjectChoice> choices = const [],
}) => BridgeHandoffOption(
  environmentId: environment,
  label: label,
  projectId: null,
  reason: reason,
  projectSelectionRequired: needsProject,
  projectChoices: choices,
);

void main() {
  testWidgets('a different arrival clears success before its job is known', (
    tester,
  ) async {
    readPlainMarkdown();
    final chat = await showChat(
      tester,
      prepare: (host) {
        host
          ..lastArrival = 'first'
          ..jobs[('thread-1', 'first')] = 'old'
          ..transfers[('thread-1', 'old')] = .succeeded;
      },
    );
    final host = chat.host;
    final observed = chat.state.thread.automationTransfer;
    final first = observed.value!;
    expect(first.status, BridgeAutomationTransferStatus.succeeded);
    host.jobs.clear();
    await chat.emit(.threadChanged);
    expect(observed.value, first);
    final lookup = host.gates['transferJob second'] = Completer<void>();
    host.lastArrival = 'second';
    await chat.emit(.threadChanged);
    expect(host.gates.containsKey('transferJob second'), isFalse);
    expect(observed.value, isNull);
    lookup.complete();
    await tester.pumpAndSettle();
    expect(observed.value, isNull);
    expect(
      await chat.state.transferStatus(first.job),
      BridgeAutomationTransferStatus.succeeded,
    );
    host
      ..jobs[('thread-1', 'second')] = 'next'
      ..transfers[('thread-1', 'next')] = .pending;
    await chat.emit(.threadChanged);
    expect(observed.value?.job.job, 'next');
    expect(observed.value?.status, BridgeAutomationTransferStatus.pending);
  });

  testWidgets(
    'a newer snapshot invalidates an older status before either reply arrives',
    (tester) async {
      readPlainMarkdown();
      final chat = await showChat(
        tester,
        prepare: (host) {
          host
            ..lastArrival = 'first'
            ..jobs[('thread-1', 'first')] = 'early'
            ..transfers[('thread-1', 'early')] = .pending;
        },
      );
      final observed = chat.state.thread.automationTransfer;
      final slow = chat.host.gates['transferStatus early'] = Completer<void>();
      chat.host.transfers[('thread-1', 'early')] = .failed;
      await chat.emit(.threadChanged);
      final snapshot = chat.session.gates['snapshot'] = Completer<void>();
      await chat.emit(.threadChanged);
      expect(chat.session.gates.containsKey('snapshot'), isFalse);
      slow.complete();
      await tester.pumpAndSettle();
      expect(observed.value?.status, BridgeAutomationTransferStatus.pending);
      chat.host
        ..lastArrival = 'second'
        ..jobs[('thread-1', 'second')] = 'next'
        ..transfers[('thread-1', 'next')] = .succeeded;
      snapshot.complete();
      await tester.pumpAndSettle();
      expect(observed.value?.job.job, 'next');
    },
  );

  testWidgets(
    'departure metadata and a missing lookup cannot reset a settled job',
    (tester) async {
      readPlainMarkdown();
      final chat = await showChat(
        tester,
        prepare: (host) {
          host.session.current = snapshotOf(handoff: _departed);
        },
      );
      final target = FakeAgentHost()
        ..environment = 'env-studio'
        ..jobs[('thread-9', 'handoff-1')] = 'original'
        ..transfers[('thread-9', 'original')] = .succeeded;
      await chat.state.addHost('ws://studio:3774', target);
      await tester.pumpAndSettle();
      final observed = chat.state.thread.automationTransfer;
      expect(observed.value?.status, BridgeAutomationTransferStatus.succeeded);
      chat.session.handoff = const BridgeHandoff(
        state: .departed,
        handoffId: 'handoff-1',
        environmentId: 'env-studio',
        label: 'New label',
        threadId: 'thread-9',
      );
      target.jobs.clear();
      await chat.emit(.threadChanged);
      target
        ..jobs[('thread-9', 'handoff-1')] = 'original'
        ..transfers[('thread-9', 'original')] = .pending;
      await chat.emit(.threadChanged);
      expect(observed.value?.status, BridgeAutomationTransferStatus.succeeded);
      target
        ..jobs[('thread-9', 'handoff-1')] = 'retry'
        ..transfers[('thread-9', 'retry')] = .pending;
      target.announceThreads(target.threadList);
      await tester.pumpAndSettle();
      expect(observed.value?.job.job, 'retry');
      expect(observed.value?.status, BridgeAutomationTransferStatus.pending);
    },
  );

  testWidgets(
    'restart without the source follows successive arrivals and ignores delayed replies',
    (tester) async {
      readPlainMarkdown();
      final chat = await showChat(
        tester,
        prepare: (host) {
          host
            ..lastArrival = 'first'
            ..jobs[('thread-1', 'first')] = 'old'
            ..transfers[('thread-1', 'old')] = .pending;
        },
      );
      final host = chat.host;
      expect(host.reads['transferStatus old'], 1);
      final observed = chat.state.thread.automationTransfer;
      final old = observed.value!.job;
      expect(observed.value?.status, BridgeAutomationTransferStatus.pending);
      final slow = host.gates['transferStatus old'] = Completer<void>();
      await chat.emit(.threadChanged);
      expect(host.gates, isNot(contains('transferStatus old')));
      host.transfers[('thread-1', 'old')] = .succeeded;
      await chat.emit(.agentChanged);
      slow.complete();
      await tester.pumpAndSettle();
      expect(observed.value?.status, BridgeAutomationTransferStatus.succeeded);
      host.transfers[('thread-1', 'old')] = .pending;
      await chat.emit(.threadChanged);
      expect(observed.value?.status, BridgeAutomationTransferStatus.succeeded);
      host.transfers[('thread-1', 'old')] = .succeeded;
      final earlier = host.gates['transferHandoff'] = Completer<void>();
      await chat.emit(.threadChanged);
      expect(host.gates, isNot(contains('transferHandoff')));
      host
        ..lastArrival = 'second'
        ..jobs[('thread-1', 'second')] = 'new'
        ..transfers[('thread-1', 'new')] = .failed;
      await chat.emit(.threadChanged);
      earlier.complete();
      await tester.pumpAndSettle();
      expect(host.reads['transferStatus new'], 1);
      expect(observed.value?.job.job, 'new');
      expect(observed.value?.status, BridgeAutomationTransferStatus.failed);
      expect(
        await chat.state.transferStatus(old),
        BridgeAutomationTransferStatus.succeeded,
      );
    },
  );

  testWidgets(
    'a restored departure finds its original job after a lost reply',
    (tester) async {
      readPlainMarkdown();
      final chat = await showChat(
        tester,
        prepare: (host) {
          host.session.current = snapshotOf(handoff: _departed);
        },
      );
      final state = chat.state;
      expect(await state.thread.departedTransfer(), isNull);
      final target = FakeAgentHost()
        ..environment = 'env-studio'
        ..lastArrival = 'later'
        ..jobs[('thread-9', 'handoff-1')] = 'original'
        ..transfers[('thread-9', 'original')] = .pending;
      await state.addHost('ws://studio:3774', target);
      await tester.pumpAndSettle();
      expect(target.reads['transferStatus original'], 1);
      final first = (await state.thread.departedTransfer())!;
      expect(first.job, 'original');
      expect(
        await state.transferStatus(first),
        BridgeAutomationTransferStatus.pending,
      );
      await state.removeHost('ws://studio:3774');
      expect(await state.transferStatus(first), isNull);
      final replacement = FakeAgentHost()
        ..environment = 'env-studio'
        ..jobs[('thread-9', 'handoff-1')] = 'original'
        ..transfers[('thread-9', 'original')] = .succeeded;
      await state.addHost('ws://new:3774', replacement);
      await tester.pumpAndSettle();
      expect(replacement.reads['transferStatus original'], 1);
      expect(
        state.thread.automationTransfer.value?.status,
        BridgeAutomationTransferStatus.succeeded,
      );
      expect(
        await state.transferStatus(first),
        BridgeAutomationTransferStatus.succeeded,
      );
      expect(
        await state.transferStatus(first),
        BridgeAutomationTransferStatus.succeeded,
      );
      await tester.pumpAndSettle();
    },
  );

  testWidgets(
    'an arrived thread finds its latest transfer without the source',
    (tester) async {
      readPlainMarkdown();
      final chat = await showChat(tester);
      final state = chat.state;
      expect(await state.thread.arrivedTransfer(), isNull);
      chat.host
        ..lastArrival = 'later'
        ..jobs[('thread-1', 'later')] = 'new'
        ..transfers[('thread-1', 'new')] = .failed;
      final latest = (await state.thread.arrivedTransfer())!;
      expect(latest.job, 'new');
      expect(
        await state.transferStatus(latest),
        BridgeAutomationTransferStatus.failed,
      );
    },
  );

  test('an answer from a replaced host cannot settle a transfer', () async {
    final hosts = AgentHostSet((_) {}, (_) {});
    addTearDown(hosts.closeAll);
    final target = FakeAgentHost()
      ..jobs[('thread-9', 'handoff-1')] = 'job'
      ..transfers[('thread-9', 'job')] = .succeeded;
    hosts.put('Studio', target, null, 'env-studio');
    final job = (await hosts.departedTransfer(_departed))!;
    final stale = hosts.transferStatus(job);
    final discovery = hosts.departedTransfer(_departed);
    hosts.put(
      'Studio',
      FakeAgentHost()..transfers[('thread-9', 'job')] = .unconfirmed,
      null,
      'env-studio',
    );
    expect(await stale, isNull);
    expect(await discovery, isNull);
    expect(
      await hosts.transferStatus(job),
      BridgeAutomationTransferStatus.unconfirmed,
    );
  });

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
              BridgeProjectChoice(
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

  testWidgets('the thread that arrived without its agent says so above the '
      'composer and tries again on the host it came from', (tester) async {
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
    chat.state.hostLabel = (_) => 'Mac Mini';
    await tester.pumpAndSettle();
    expect(find.text('News bot is still on Mac Mini'), findsOneWidget);
    expect(
      find.text(
        'This thread continues here without its memory, routines and '
        'capability set.',
      ),
      findsOneWidget,
    );
    expect(find.text('Open on Studio'), findsNothing);
    expect(find.byType(Composer), findsOneWidget);

    mini.failures['finishMove'] = StateError('Studio is asleep');
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(mini.calls, contains('finish move thread-7'));
    expect(find.textContaining('Studio is asleep'), findsOneWidget);

    await chat.open('thread-2');
    expect(find.text('News bot is still on Mac Mini'), findsNothing);
  });

  testWidgets('in 360 px with large text the notice stays readable and the '
      'keyboard reaches its buttons', (tester) async {
    const label = 'Mac Studio von Benedikt im Keller';
    const reason =
        '$label uses no capability sets, so the limits of this thread would '
        "not hold there. Connect $label under Agent hosts in Liquid's "
        'Settings, so that it follows your Workspace, then try again.';
    final chat = await showChat(
      tester,
      prepare: (host) =>
          host.unfinishedMoveList = [_left(label: label, reason: reason)],
    );
    final state = chat.state;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: MediaQuery.withClampedTextScaling(
          minScaleFactor: 2,
          child: Align(
            child: SizedBox(
              width: 360,
              child: UnfinishedMoveNotice(
                state: state,
                unfinished: state.unfinishedMoves.of(state.thread.key)!,
                onOpen: () {},
              ),
            ),
          ),
        ),
      ),
    );
    final pane = tester.getRect(find.byType(UnfinishedMoveNotice));
    final said = tester.getRect(find.text(reason));
    expect(said.width, greaterThan(200));
    final again = find.widgetWithText(GhostButton, 'Try again');
    for (final button in [
      again,
      find.widgetWithText(GhostButton, 'Open on $label'),
    ]) {
      final at = tester.getRect(button);
      expect(at.top, greaterThan(said.bottom));
      expect(at.right, lessThanOrEqualTo(pane.right));
    }

    bool on(Finder button) => Focus.of(
      tester.element(find.descendant(of: button, matching: find.byType(Text))),
    ).hasFocus;
    for (final button in [
      find.widgetWithText(GhostButton, 'Open on $label'),
      again,
    ]) {
      await tester.sendKeyEvent(.tab);
      await tester.pump();
      expect(on(button), isTrue);
    }
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expect(chat.host.calls, contains('finish move thread-1'));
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
      }
    },
  );

  testWidgets('a capability set that did not arrive is told on both hosts', (
    tester,
  ) async {
    readPlainMarkdown();
    await showChat(
      tester,
      prepare: (host) {
        host.session.current = snapshotOf(handoff: _departed);
        host.unfinishedMoveList = [_left(agent: null, limited: true)];
      },
    );
    const title = 'The capability set did not arrive on Studio';
    expect(find.text(title), findsOneWidget);
    expect(find.text('The thread continues there without it.'), findsOneWidget);

    await showChat(
      tester,
      prepare: (host) => host.unfinishedMoveList = [
        _left(
          environment: fakeEnvironment,
          arrivedAs: 'thread-1',
          thread: 'thread-7',
          agent: null,
          limited: true,
        ),
      ],
    );
    expect(find.text(title), findsOneWidget);
    expect(find.text('This thread continues here without it.'), findsOneWidget);
  });
}
