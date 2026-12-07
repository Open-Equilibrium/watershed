import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _lisbon = BridgeArea(id: 'area-lisbon', name: 'Lisbon');

const _habits = BridgeAppEntry(
  id: 'app-habits',
  page: 'page-1',
  name: 'Habits',
);

class _Chat {
  _Chat(this.kit, this.host);

  final PageKit kit;
  final FakeAgentHost host;
}

BridgeAgentGrant _grant(
  String thread,
  BridgeGrantState state, {
  String? role,
  String? area,
  int? expires,
  String profile = 'agent-scribe',
}) => BridgeAgentGrant(
  thread: thread,
  profile: profile,
  role: role,
  area: area,
  expires: expires,
  state: state,
);

BridgeProposal _proposal(
  String id,
  String thread,
  String description, {
  BridgeSensitive? sensitive,
}) => BridgeProposal(
  id: id,
  actor: const BridgeActor(
    kind: BridgeActorKind.agent,
    id: 'agent-scribe',
    person: 'Benedikt',
  ),
  thread: thread,
  sensitive: sensitive,
  at: 0,
  description: description,
);

BridgeApp _checkedDraft(
  String thread, {
  List<BridgeDraftConnection> connections = const [],
}) => BridgeApp(
  actions: const [],
  connections: const [],
  draft: BridgeAppDraft(
    files: const [],
    check: 'built, 3 actions and 5 clicks passed on test data',
    author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
    thread: thread,
    changes: const [],
    connections: connections,
  ),
  versions: const [
    BridgeAppVersion(
      number: 1,
      action: 'first',
      at: 0,
      author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
      summary: 'First version',
      inUse: true,
    ),
  ],
);

Future<_Chat> _chat(
  WidgetTester tester, {
  List<BridgeAgentGrant> grants = const [],
  List<BridgeProposal> proposals = const [],
  Map<String, BridgeApp> drafts = const {},
  List<BridgeAgent> agents = const [],
  bool persistent = true,
}) async {
  final host = FakeAgentHost(session: FakeSession(id: 'thread-scribe'))
    ..agentList = [
      if (persistent) agentOf('scribe', thread: 'thread-scribe'),
      ...agents,
    ]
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
        ..proposals = proposals
        ..apps.addAll(drafts.isEmpty ? const [] : const [_habits])
        ..appSummaries.addAll(drafts)
        ..appSources['app-habits'] = (
          'app.ts',
          {'app.ts': 'export default 1;', 'ui.tsx': 'Old line\n'},
        );
    },
  );
  return _Chat(kit, host);
}

Future<void> _pick(WidgetTester tester, String option) => tap(
  tester,
  find.descendant(of: find.byType(Menu), matching: find.text(option)),
);

void main() {
  setUp(() => ChatMarkdown.read = (text) => plainMarkdown(text, true));

  testWidgets(
    'a grant the thread asked for waits in its Chat, and Allow sends the chosen Role, Area and Duration',
    (tester) async {
      final chat = await _chat(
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

      expect(chat.kit.fake.grantAllowed.single, (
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
      final chat = await _chat(
        tester,
        grants: [_grant('thread-scribe', BridgeGrantState.requested)],
      );

      await tap(tester, find.text('Deny'));

      expect(chat.kit.fake.grantDenied, ['thread-scribe']);
      expectNone(find.text('scribe wants to work in your Workspace'));
      expectOne(find.text('Denied'));
    },
  );

  testWidgets(
    'an allowed grant collapses to its line, and Revoke asks in the shared dialog before it revokes',
    (tester) async {
      final chat = await _chat(
        tester,
        grants: [
          _grant('thread-scribe', BridgeGrantState.allowed, role: canEdit),
        ],
      );
      expectOne(find.text('Allowed as Can edit · while this thread runs'));

      await tap(tester, find.byKey(const Key('revoke grant')));
      expectOne(find.text('Revoke scribe’s access?'));
      expect(chat.kit.fake.grantRevoked, isEmpty);
      await tap(tester, find.widgetWithText(DangerButton, 'Revoke'));

      expect(chat.kit.fake.grantRevoked, ['thread-scribe']);
      expectNone(find.text('Allowed as Can edit · while this thread runs'));
    },
  );

  testWidgets(
    'a proposal by this thread waits in its Chat, and Allow on a deletion asks first and then approves it',
    (tester) async {
      final chat = await _chat(
        tester,
        proposals: [
          _proposal(
            'proposal-1',
            'thread-scribe',
            'Delete the Page “Lisbon”',
            sensitive: BridgeSensitive.deletion,
          ),
          _proposal(
            'proposal-2',
            'thread-other',
            'Delete the Page “Porto”',
            sensitive: BridgeSensitive.deletion,
          ),
        ],
      );

      expectOne(find.text('scribe proposes a change'));
      expectOne(find.text('Delete the Page “Lisbon”'));
      expectNone(find.text('Delete the Page “Porto”'));

      await tap(tester, find.text('Allow'));
      expectOne(find.text('Allow this deletion?'));
      expect(chat.kit.fake.approved, isEmpty);
      await tap(tester, find.widgetWithText(DangerButton, 'Allow'));

      expect(chat.kit.fake.approved, ['proposal-1']);
      expectNone(find.text('scribe proposes a change'));
      expectOne(find.text('Allowed · Delete the Page “Lisbon”'));
    },
  );

  testWidgets(
    'allowing a permission change asks first in a dialog named for it',
    (tester) async {
      final chat = await _chat(
        tester,
        proposals: [
          _proposal(
            'proposal-1',
            'thread-scribe',
            'Protect the Page “Lisbon”',
            sensitive: BridgeSensitive.permission,
          ),
        ],
      );

      await tap(tester, find.text('Allow'));
      expectOne(find.text('Allow this permission change?'));
      expect(chat.kit.fake.approved, isEmpty);
    },
  );

  testWidgets(
    'allowing a change that is neither a deletion nor a permission change applies at once',
    (tester) async {
      final chat = await _chat(
        tester,
        proposals: [
          _proposal(
            'proposal-1',
            'thread-scribe',
            'Add the Automation “Weekly”',
            sensitive: BridgeSensitive.automation,
          ),
        ],
      );

      await tap(tester, find.text('Allow'));

      expect(chat.kit.fake.approved, ['proposal-1']);
      expectNone(find.textContaining('Allow this'));
      expectOne(find.text('Allowed · Add the Automation “Weekly”'));
    },
  );

  testWidgets(
    'Discard asks in the shared dialog, and Apply as v2 applies the draft as the next version',
    (tester) async {
      final chat = await _chat(
        tester,
        drafts: {'app-habits': _checkedDraft('thread-scribe')},
      );

      await tap(tester, find.text('Discard'));
      expectOne(find.text('Discard the draft?'));
      expect(
        chat.kit.fake.applied.map((change) => change.kind),
        isNot(contains(BridgeMutationKind.discardAppDraft)),
      );
      await tap(tester, find.widgetWithText(DangerButton, 'Discard draft'));
      expect(
        chat.kit.fake.applied.map((change) => change.kind),
        contains(BridgeMutationKind.discardAppDraft),
      );

      await tap(tester, find.text('Apply as v2'));
      expect(chat.kit.fake.applied.last.kind, BridgeMutationKind.applyAppDraft);
      expect(chat.kit.fake.applied.last.version, 2);
    },
  );

  testWidgets('a draft another thread wrote does not show in this Chat', (
    tester,
  ) async {
    await _chat(tester, drafts: {'app-habits': _checkedDraft('thread-other')});

    expectNone(find.text('Draft of Habits · checked'));
  });

}
