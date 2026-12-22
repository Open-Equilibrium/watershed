import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/approval_card.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/session/project_approvals.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/providers_pane.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _otherRoot = '/work/other';
const _always = 'Always allow in this project';

final _request = approvalOf(
  'a1',
  options: const [
    BridgeApprovalOption(decision: 'decline', label: 'Decline'),
    BridgeApprovalOption(
      decision: 'acceptAlways',
      label: 'Always allow',
      forProject: true,
    ),
    BridgeApprovalOption(decision: 'accept', label: 'Approve'),
  ],
);

BridgeLineage _childOf(String parent, BridgeLineageRelation relation) =>
    lineageOf(
      rows: [
        BridgeLineageRow(
          threadId: parent,
          relation: relation,
          group: BridgeLineageGroup.active,
          title: 'Parent',
          statusLabel: 'Done',
          failed: false,
          mergeTarget: false,
        ),
      ],
    );

void main() {
  setUp(readPlainMarkdown);

  testWidgets('a project approval waits under More with its own name and is '
      'sent once chosen', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [runningTurn(1)],
      requests: [_request],
    );
    expectNone(find.text(_always));
    await tap(tester, find.text('More'));
    await tap(tester, find.text(_always));
    expect(chat.actions, ['respond a1 acceptAlways']);
  });

  group('a project approval is offered', () {
    late FakeAgentHost host;
    late SessionState state;
    late SessionState beside;

    Future<void> start(WidgetTester tester, {BridgeLineage? family}) async {
      host = FakeAgentHost()
        ..threadList = [
          threadOf('thread-1'),
          threadOf('thread-2'),
          threadOf('thread-far'),
        ]
        ..threadRoots['thread-far'] = _otherRoot;
      for (final id in ['thread-1', 'thread-2', 'thread-far']) {
        host.sessions[id] = FakeSession()..family = family ?? lineageOf();
      }
      state = SessionState(host);
      await tester.pump();
      await state.loadStart();
      beside = SessionState.beside(state);
      addTearDown(state.dispose);
    }

    HostThread listed(String id) =>
        state.recent.value.firstWhere((listed) => listed.thread.id == id);

    testWidgets('in the open thread, and beside it only within its project '
        'and host', (tester) async {
      await start(tester);
      expect(offersProjectApproval(state), isFalse);
      await state.openListed(listed('thread-1'));
      await tester.pump();
      expect(offersProjectApproval(state), isTrue);

      await beside.place(listed('thread-2'));
      await tester.pump();
      expect(offersProjectApproval(beside), isTrue);
      await beside.place(listed('thread-far'));
      await tester.pump();
      expect(offersProjectApproval(beside), isFalse);

      final far = FakeAgentHost()
        ..environment = 'env-far'
        ..threadList = [threadOf('thread-9')];
      await state.addHost('far:1', far);
      await beside.place(listed('thread-9'));
      await tester.pump();
      expect(beside.thread.root, state.thread.root);
      expect(offersProjectApproval(beside), isFalse);
    });

    testWidgets('to an agent only when it was started in the same project', (
      tester,
    ) async {
      for (final relation in [
        BridgeLineageRelation.parentAgent,
        BridgeLineageRelation.parentThread,
      ]) {
        for (final (parent, offered) in [
          ('thread-2', true),
          ('thread-far', false),
          ('thread-unknown', false),
        ]) {
          await start(tester, family: _childOf(parent, relation));
          await state.openListed(listed('thread-1'));
          await tester.pump();
          expect(
            offersProjectApproval(state),
            offered,
            reason: '$relation $parent',
          );
        }
      }
    });

    testWidgets('never before the related threads are known, nor to a '
        'persistent agent away from its project', (tester) async {
      await start(tester);
      await state.openListed(listed('thread-1'));
      await tester.pump();
      state.thread.lineage.value = null;
      expect(offersProjectApproval(state), isFalse);

      host.agentList = [
        agentOf('news', thread: 'thread-0', threads: ['thread-far']),
      ];
      await state.agents.load();
      await state.openListed(listed('thread-far'));
      await tester.pump();
      expect(offersProjectApproval(state), isFalse);
    });

    testWidgets('and is missing from the card when it may not be given', (
      tester,
    ) async {
      await start(tester);
      await state.openListed(listed('thread-1'));
      await beside.place(listed('thread-far'));
      await pumpApp(
        tester,
        Scaffold(
          body: ApprovalRow(
            state: beside,
            thread: beside.thread,
            request: _request,
            approval: _request.approval!,
          ),
        ),
      );
      expectOne(find.text('Approve'));
      expectNone(find.text('More'));
      expectNone(find.text(_always));
    });
  });

  group('the tools always allowed', () {
    Future<void> show(WidgetTester tester, FakeAgentHost host) => pumpApp(
      tester,
      Scaffold(body: ProvidersPane(host: host)),
      size: const Size(900, 1200),
    );

    testWidgets('are listed with their project and provider and revoked one '
        'by one or together', (tester) async {
      final host = FakeAgentHost()
        ..toolApprovalList = [
          toolApprovalOf('create_threads'),
          toolApprovalOf('preview_open', project: 'web', provider: 'Codex 2'),
          toolApprovalOf('html_render'),
        ];
      await show(tester, host);
      expectOne(find.text('3 always allowed'));
      expectNone(find.text('create_threads'));
      await tap(tester, find.text('T3 Code tools'));
      expectOne(find.text('web · Codex 2'));

      final gate = host.gates['revokeToolApprovals'] = Completer<void>();
      await tap(
        tester,
        find.bySemanticsLabel(
          'Revoke approval for create_threads · acme-api · Codex',
        ),
      );
      expect(host.calls, ['revoke create_threads']);
      expectOne(find.text('create_threads'));
      gate.complete();
      await tester.pumpAndSettle();
      expectNone(find.text('create_threads'));
      expectOne(find.text('2 always allowed'));

      await tap(tester, find.text('Reset all'));
      expect(host.calls.last, 'revoke preview_open, html_render');
      expectNone(find.text('T3 Code tools'));
    });

    testWidgets('stay listed when the host does not confirm the revoke', (
      tester,
    ) async {
      final host = FakeAgentHost()
        ..toolApprovalList = [toolApprovalOf('create_threads')]
        ..failures['revokeToolApprovals'] = 'offline';
      await show(tester, host);
      await tap(tester, find.text('T3 Code tools'));
      await tap(tester, find.text('Revoke'));
      expectOne(find.text('create_threads'));
      expectOne(find.textContaining('Could not revoke the approval'));

      host.failures['toolApprovals'] = 'offline';
      await tap(tester, find.text('Revoke'));
      expectOne(find.text('create_threads'));
      expectOne(find.textContaining('Could not read the approved tools'));
    });

    testWidgets('say so when they cannot be read', (tester) async {
      await show(
        tester,
        FakeAgentHost()..failures['toolApprovals'] = 'offline',
      );
      expectOne(find.textContaining('Could not read the approved tools'));
      expectNone(find.textContaining('always allowed'));
    });
  });
}
