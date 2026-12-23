import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/session.dart' show BridgeThreadSummary;
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';
import 'row_agents_kit.dart' show workerOf;

const _lisbon = BridgeArea(id: 'area-lisbon', name: 'Lisbon');

const _habits = BridgeAppEntry(
  id: 'app-habits',
  page: 'page-1',
  name: 'Habits',
);

const _here = fakeEnvironment;

class _Chat(
  final PageKit kit,
  final FakeAgentHost host,
  final SessionState state,
);

BridgeAgentGrant _grant(
  String thread,
  BridgeGrantState state, {
  String? role,
  String? area,
  int? expires,
  String profile = 'agent-scribe',
  String host = _here,
}) => BridgeAgentGrant(
  host: host,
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
  String? host = _here,
  String? template,
  String? title,
  String? area,
  String? under,
  String? joins,
}) => BridgeProposal(
  under: under,
  joins: joins,
  template: template,
  title: title,
  area: area,
  host: host,
  id: id,
  actor: const BridgeActor(
    kind: .agent,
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
  String host = _here,
}) => BridgeApp(
  actions: const [],
  connections: const [],
  draft: BridgeAppDraft(
    host: host,
    files: const [],
    check: 'built, 3 actions and 5 clicks passed on test data',
    author: BridgeActor(kind: .person, id: 'benedikt'),
    thread: thread,
    changes: const [],
    connections: connections,
  ),
  versions: const [
    BridgeAppVersion(
      number: 1,
      action: 'first',
      at: 0,
      author: BridgeActor(kind: .person, id: 'benedikt'),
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
  List<BridgeThreadSummary> threads = const [],
  bool persistent = true,
  Map<String, BridgeTemplatePreview> previews = const {},
}) async {
  final host = FakeAgentHost(session: FakeSession(id: 'thread-scribe'))
    ..threadList = threads
    ..agentList = [
      if (persistent) agentOf('scribe', thread: 'thread-scribe'),
      ...agents,
    ]
    ..session.current = snapshotOf(
      transcript: [userMessage(1, 'Plan the trip'), reply(1, 'Looking.')],
    )
    ..session.chosen = choiceOf('claude-opus-5-5');
  final state = SessionState(host)..clock = () => DateTime(2026, 12, 1, 10);
  await tester.pump();
  await state.openThread('thread-scribe', root: acmeRoot);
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
        ..previews.addAll(previews)
        ..apps.addAll(drafts.isEmpty ? const [] : const [_habits])
        ..appSummaries.addAll(drafts)
        ..appSources['app-habits'] = (
          'app.ts',
          {'app.ts': 'export default 1;', 'ui.tsx': 'Old line\n'},
        );
    },
  );
  return _Chat(kit, host, state);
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
          _grant('thread-scribe', .requested),
          _grant('thread-other', .requested),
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
        grants: [_grant('thread-scribe', .requested)],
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
        grants: [_grant('thread-scribe', .allowed, role: canEdit)],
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
            sensitive: .deletion,
          ),
          _proposal(
            'proposal-2',
            'thread-other',
            'Delete the Page “Porto”',
            sensitive: .deletion,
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

  testWidgets('a proposed Page from a template says everything it brings and '
      'that nothing of it is switched on', (tester) async {
    final chat = await _chat(
      tester,
      previews: const {
        'board': BridgeTemplatePreview(
          title: 'Ticket board',
          about: 'Tickets for a small team.',
          pages: [],
          tables: [
            BridgePreviewTable(name: 'Tickets', fields: 6, links: ['Epics']),
            BridgePreviewTable(name: 'Epics', fields: 2, links: []),
          ],
          shared: [],
          views: [],
          automations: [
            BridgePreviewAutomation(
              name: 'Assign a ticket',
              missing: [.project, .access],
            ),
          ],
          board: [],
        ),
      },
      proposals: [
        _proposal(
          'proposal-1',
          'thread-scribe',
          'Make a Page from “Ticket board”',
          template: 'board',
          area: 'area-lisbon',
        ),
        _proposal(
          'proposal-2',
          'thread-scribe',
          'Make the Page “Q1” from “Ticket board”',
          template: 'board',
          title: 'Q1',
          area: 'area-lisbon',
        ),
        _proposal(
          'proposal-3',
          'thread-scribe',
          'Make the Page “Q2” from “Ticket board”',
          template: 'board',
          title: 'Q2',
          area: 'area-lisbon',
          under: 'Plans',
          joins: 'Sprints',
        ),
      ],
    );

    expectOne(find.text('Make “Ticket board” in Lisbon?'));
    expectOne(find.text('Make “Q1” from “Ticket board” in Lisbon?'));
    expectOne(
      find.text('Make “Q2” from “Ticket board” under “Plans” in Lisbon?'),
    );
    expectOne(find.text('It becomes part of the template “Sprints”.'));
    expect(find.text('Proposed by scribe'), findsNWidgets(3));
    expect(
      find.textContaining('Tickets with 6 fields, Epics with 2.'),
      findsNWidgets(3),
    );
    expect(
      find.textContaining('Assign a ticket. Only you can switch it on.'),
      findsNWidgets(3),
    );
    await tap(tester, find.text('Allow').first);
    expect(chat.kit.fake.approved, ['proposal-1']);
  });

  testWidgets(
    'a proposed move is not approved while a thread works on its row',
    (tester) async {
      final chat = await _chat(
        tester,
        proposals: [
          _proposal('proposal-1', 'thread-scribe', 'Move APP-1 to Requests'),
        ],
        threads: [threadOf('fix', title: 'Fix the export', running: true)],
      );
      chat.kit.fake.workersProposed = [workerOf('fix', host: _here)];
      await tester.pumpAndSettle();

      await tap(tester, find.text('Allow'));
      expectOne(find.textContaining('The thread “Fix the export” on This Mac'));
      expectOne(find.widgetWithText(PrimaryButton, 'Open thread'));
      expect(chat.kit.fake.approved, isEmpty);
      await tap(tester, find.text('Close'));

      chat.kit.fake.workersProposed = const [];
      await tap(tester, find.text('Allow'));
      expect(chat.kit.fake.approved, ['proposal-1']);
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
      expectNone(find.text('Nothing is lost.'));
      expect(chat.kit.fake.applied.last.kind, BridgeMutationKind.applyAppDraft);
      expect(chat.kit.fake.applied.last.version, 2);
      expect(chat.kit.fake.applied.last.confirm, isFalse);
    },
  );

  testWidgets(
    'a thread shows only what was asked on its own agent host, although another host has a thread with the same ID',
    (tester) async {
      final chat = await _chat(
        tester,
        grants: [
          _grant('thread-scribe', .requested, host: 'laptop'),
          _grant('thread-scribe', .requested, host: ''),
        ],
        proposals: [
          _proposal(
            'proposal-1',
            'thread-scribe',
            'Delete the Page “Lisbon”',
            host: 'laptop',
          ),
          _proposal(
            'proposal-2',
            'thread-scribe',
            'Delete the Page “Porto”',
            host: null,
          ),
        ],
        drafts: {'app-habits': _checkedDraft('thread-scribe', host: 'laptop')},
      );

      expectNone(find.textContaining('wants to work in your Workspace'));
      expectNone(find.textContaining('proposes a change'));
      expectNone(find.text('Discard'));

      chat.kit.fake
        ..agentGrants = [_grant('thread-scribe', .requested)]
        ..announce(const BridgeResource(kind: .workspace));
      await tester.pumpAndSettle();
      expectOne(find.text('scribe wants to work in your Workspace'));
    },
  );

  testWidgets(
    'a request from another agent host is named without that host’s agent and opens its thread there',
    (tester) async {
      final chat = await _chat(tester);
      chat.kit.fake
        ..agentGrants = [_grant('thread-scribe', .requested, host: 'laptop')]
        ..announce(const BridgeResource(kind: .workspace));
      await tester.pumpAndSettle();

      final notice = chat.state.notices.value.single;
      expect(notice.text, 'The agent wants to work in your Workspace');
      notice.open!();
      await tester.pumpAndSettle();
      expect(chat.state.thread.key, (
        environment: 'laptop',
        thread: 'thread-scribe',
      ));
    },
  );
}
