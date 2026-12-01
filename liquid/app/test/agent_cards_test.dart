import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _lisbon = BridgeArea(id: 'area-lisbon', name: 'Lisbon');

BridgeAgentGrant _grant(
  String thread,
  BridgeGrantState state, {
  String? role,
  String? area,
  int? expires,
}) => BridgeAgentGrant(
  thread: thread,
  profile: 'agent-scribe',
  role: role,
  area: area,
  expires: expires,
  state: state,
);

BridgeProposal _proposal(String id, String thread, String description) =>
    BridgeProposal(
      id: id,
      actor: const BridgeActor(
        kind: BridgeActorKind.agent,
        id: 'agent-scribe',
        person: 'Benedikt',
      ),
      thread: thread,
      at: 0,
      description: description,
    );

Future<PageKit> _chat(
  WidgetTester tester, {
  List<BridgeAgentGrant> grants = const [],
  List<BridgeProposal> proposals = const [],
}) async {
  final host = FakeAgentHost(session: FakeSession(id: 'thread-scribe'))
    ..agentList = [agentOf('scribe', thread: 'thread-scribe')]
    ..session.current = snapshotOf(
      transcript: [userMessage(1, 'Plan the trip'), reply(1, 'Looking.')],
    )
    ..session.chosen = choiceOf('claude-opus-5-5');
  final state = SessionState(host)..clock = () => DateTime(2026, 12, 1, 10);
  await state.open('thread-scribe', root: acmeRoot);
  final kit = PageKit();
  await kit.show(
    tester,
    [],
    session: state,
    before: () {
      kit.fake
        ..areas.add(_lisbon)
        ..agentGrants = grants
        ..proposals = proposals;
    },
  );
  return kit;
}

Future<void> _pick(WidgetTester tester, String option) => tap(
  tester,
  find.descendant(of: find.byType(Menu), matching: find.text(option)),
);

void main() {
  testWidgets(
    'a grant the thread asked for waits in its Chat, and Allow sends the chosen Role, Area and Duration',
    (tester) async {
      final kit = await _chat(
        tester,
        grants: [
          _grant('thread-scribe', BridgeGrantState.requested),
          _grant('thread-other', BridgeGrantState.requested),
        ],
      );

      expectOne(find.text('scribe wants to work in your Workspace'));
      expectNone(find.text('The agent wants to work in your Workspace'));
      Finder inRow(String key, String text) =>
          find.descendant(of: find.byKey(Key(key)), matching: find.text(text));
      expectOne(inRow('grant role', 'Can edit'));
      expectOne(inRow('grant area', 'All areas'));
      expectOne(inRow('grant duration', 'While this thread runs'));

      await tap(tester, find.byKey(const Key('grant area')));
      await _pick(tester, 'Lisbon');
      await tap(tester, find.byKey(const Key('grant duration')));
      await _pick(tester, 'For 1 hour');
      await tap(tester, find.text('Allow'));

      expect(kit.fake.grantAllowed.single, (
        thread: 'thread-scribe',
        role: canEdit,
        area: 'area-lisbon',
        expires: DateTime(2026, 12, 1, 11).millisecondsSinceEpoch,
      ));
      expectNone(find.text('scribe wants to work in your Workspace'));
      expectOne(find.text('Allowed as Can edit in Lisbon · until 11:00'));
    },
  );

  testWidgets(
    'Deny leaves the thread without access and the card collapses to Denied',
    (tester) async {
      final kit = await _chat(
        tester,
        grants: [_grant('thread-scribe', BridgeGrantState.requested)],
      );

      await tap(tester, find.text('Deny'));

      expect(kit.fake.grantDenied, ['thread-scribe']);
      expectNone(find.text('scribe wants to work in your Workspace'));
      expectOne(find.text('Denied'));
    },
  );

  testWidgets(
    'an allowed grant collapses to its line, and Revoke asks in the shared dialog before it revokes',
    (tester) async {
      final kit = await _chat(
        tester,
        grants: [
          _grant('thread-scribe', BridgeGrantState.allowed, role: canEdit),
        ],
      );
      expectOne(find.text('Allowed as Can edit · while this thread runs'));

      await tap(tester, find.byKey(const Key('revoke grant')));
      expectOne(find.text('Revoke scribe’s access?'));
      expect(kit.fake.grantRevoked, isEmpty);
      await tap(tester, find.widgetWithText(DangerButton, 'Revoke'));

      expect(kit.fake.grantRevoked, ['thread-scribe']);
      expectNone(find.text('Allowed as Can edit · while this thread runs'));
    },
  );

  testWidgets(
    'a proposal by this thread waits in its Chat, and Allow approves it and collapses to the change',
    (tester) async {
      final kit = await _chat(
        tester,
        proposals: [
          _proposal('proposal-1', 'thread-scribe', 'Delete the Page “Lisbon”'),
          _proposal('proposal-2', 'thread-other', 'Delete the Page “Porto”'),
        ],
      );

      expectOne(find.text('scribe proposes a change'));
      expectOne(find.text('Delete the Page “Lisbon”'));
      expectNone(find.text('Delete the Page “Porto”'));

      await tap(tester, find.text('Allow'));

      expect(kit.fake.approved, ['proposal-1']);
      expectNone(find.text('scribe proposes a change'));
      expectOne(find.text('Allowed · Delete the Page “Lisbon”'));
    },
  );

  testWidgets('Deny collapses a proposal to Denied with its change', (
    tester,
  ) async {
    final kit = await _chat(
      tester,
      proposals: [
        _proposal('proposal-1', 'thread-scribe', 'Delete the Page “Lisbon”'),
      ],
    );

    await tap(tester, find.text('Deny'));

    expect(kit.fake.proposalDenied, ['proposal-1']);
    expectOne(find.text('Denied · Delete the Page “Lisbon”'));
  });
}
