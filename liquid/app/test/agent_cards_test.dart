import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/session.dart' show BridgeThreadSummary;
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'core_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart' show workerIn;

const _here = fakeEnvironment;
const _thread = 'thread-scribe';

class _Chat(
  final CoreKit kit,
  final FakeAgentHost host,
  final SessionState state,
) {
  CoreWorkspace get core => kit.core;

  Iterable<BridgeMutationKind> get applied =>
      core.applied.map((change) => change.kind);
}

extension on CoreWorkspace {
  void asksToWork(String thread, {String host = _here}) => expect(
    () => agent(
      'status',
      const {},
      thread: thread,
      host: host,
      profile: 'agent-scribe',
    ),
    throwsStateError,
  );

  void allowScribe(
    String thread, {
    String host = _here,
    String role = canEdit,
  }) => allowAgent(
    thread: thread,
    host: host,
    profile: 'agent-scribe',
    role: role,
  );

  void proposesToDelete(String table, String thread, {String host = _here}) {
    allowScribe(thread, host: host);
    agent(
      'row rm',
      {
        'table': table,
        'rows': [rowsOf(table).first.id],
      },
      thread: thread,
      host: host,
      profile: 'agent-scribe',
    );
  }

  void proposesToMove(String table, String to, String thread) {
    allowScribe(thread);
    agent(
      'row move',
      {
        'row': [rowsOf(table).first.id],
        'to': to,
      },
      thread: thread,
      host: _here,
      profile: 'agent-scribe',
    );
  }

  void drafts(String thread, {String host = _here}) {
    allowScribe(thread, host: host);
    void run(String command, Map<String, Object?> args) => agent(
      command,
      {'app': 'Habits', ...args},
      thread: thread,
      host: host,
      profile: 'agent-scribe',
    );
    run('app draft write', {
      'path': 'notes.ts',
      'text': 'export const drafted = ${calls.length};',
    });
    run('app check', const {});
    run('app check', {'done': true});
  }

  String get lisbon => areas.firstWhere((area) => area.name == 'Lisbon').id;
}

Future<_Chat> _chat(
  WidgetTester tester, {
  void Function(CoreWorkspace core)? before,
  List<BridgeAgent> agents = const [],
  List<BridgeThreadSummary> threads = const [],
  bool persistent = true,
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
  final state = SessionState(host)..clock = () => DateTime(2099, 12, 1, 10);
  await tester.pump();
  await state.openThread('thread-scribe', root: acmeRoot);
  final kit = CoreKit();
  await kit.show(
    tester,
    [],
    session: state,
    before: () {
      final area = kit.change(mutation(.createArea, text: 'Lisbon')).area;
      final page = kit
          .change(mutation(.createPage, area: area, text: 'Trip'))
          .page!;
      for (final name in ['Lisbon', 'Porto']) {
        final table = kit
            .change(mutation(.createTable, area: area, text: name))
            .block!;
        kit.core.person({
          'AddRow': {'block': table, 'place': 'Last', 'cells': <Object>[]},
        });
      }
      kit.core.addApp(page, 'Habits');
      before?.call(kit.core);
    },
  );
  return _Chat(kit, host, state);
}

BridgeAgentGrant _copyOf(
  BridgeAgentGrant grant, [
  BridgeGrantState state = .allowed,
]) => BridgeAgentGrant(
  host: grant.host,
  hostName: grant.hostName,
  linked: grant.linked,
  thread: grant.thread,
  profile: grant.profile,
  role: grant.role,
  expires: grant.expires,
  state: state,
);

String _tableOf(CoreWorkspace core, String name) =>
    core.tables.firstWhere((table) => table.name == name).id;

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
        before: (core) => core
          ..asksToWork(_thread)
          ..asksToWork('thread-other'),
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

      final allowed = chat.core.grants.firstWhere(
        (grant) => grant.thread == _thread,
      );
      expect(
        (allowed.state, allowed.role, allowed.area, allowed.expires),
        (
          BridgeGrantState.allowed,
          canEdit,
          chat.core.lisbon,
          DateTime(2099, 12, 1, 11).millisecondsSinceEpoch,
        ),
      );
      expectNone(find.text('scribe wants to work in your Workspace'));
      expectOne(find.text('Allowed as Can edit in Lisbon · until 11:00'));
    },
  );

  testWidgets(
    'Deny leaves the thread without access and the card collapses to Denied',
    (tester) async {
      final chat = await _chat(
        tester,
        before: (core) => core.asksToWork(_thread),
      );

      await tap(tester, find.text('Deny'));

      expect(chat.core.grants.single.state, BridgeGrantState.denied);
      expectNone(find.text('scribe wants to work in your Workspace'));
      expectOne(find.text('Denied'));
    },
  );

  testWidgets(
    'an allowed grant collapses to its line, and Revoke asks in the shared dialog before it revokes',
    (tester) async {
      final chat = await _chat(
        tester,
        before: (core) => core.allowScribe(_thread),
      );
      expectOne(find.text('Allowed as Can edit · while this thread runs'));

      await tap(tester, find.byKey(const Key('revoke grant')));
      expectOne(find.text('Revoke scribe’s access?'));
      expect(chat.core.grants.single.state, BridgeGrantState.allowed);
      await tap(tester, find.widgetWithText(DangerButton, 'Revoke'));

      expect(chat.core.grants.single.state, BridgeGrantState.revoked);
      expectNone(find.text('Allowed as Can edit · while this thread runs'));
    },
  );

  testWidgets('the access of a thread on a linked host says how long it lasts '
      'and why it ended', (tester) async {
    final grant = BridgeAgentGrant(
      host: _here,
      hostName: 'Build server',
      linked: true,
      thread: _thread,
      profile: 'other-agents',
      role: canView,
      expires: DateTime(2099, 12, 8, 9).millisecondsSinceEpoch,
      state: .allowed,
    );
    final chat = await _chat(tester);
    Future<void> show(BridgeAgentGrant grant, DateTime now) async {
      chat.state.clock = () => now;
      chat.kit.workspace.agentWork.grants.value = [grant];
      await tester.pumpAndSettle();
    }

    for (final (now, left) in [
      (DateTime(2099, 12, 1, 10), '7 days left'),
      (DateTime(2099, 12, 7, 8), '2 days left'),
      (DateTime(2099, 12, 7, 10), '23 hours left'),
      (DateTime(2099, 12, 8, 8, 30), '1 hour left'),
    ]) {
      await show(_copyOf(grant), now);
      expectOne(find.text('Allowed as Can view · $left'));
    }
    await tap(tester, find.byKey(const Key('revoke grant')));
    expectNone(find.textContaining('It can ask again.'));
    await tap(tester, find.widgetWithText(DangerButton, 'Revoke'));

    await show(_copyOf(grant), DateTime(2099, 12, 8, 9));
    expectOne(find.text('Access ended after 7 days'));
    expectNone(find.byKey(const Key('revoke grant')));
    await show(_copyOf(grant, .unlinked), DateTime(2099, 12, 2));
    expectOne(find.text('Access ended when Build server was unlinked'));
    chat.kit.core.link('env-other');
    await tester.pumpAndSettle();
    await show(_copyOf(grant, .unlinked), DateTime(2099, 12, 3));
    expectOne(
      find.textContaining('when “Build server” with host ID ${grant.host} was'),
    );
  });

  testWidgets(
    'a proposal by this thread waits in its Chat, and Allow on a deletion asks first and then approves it',
    (tester) async {
      final chat = await _chat(
        tester,
        before: (core) => core
          ..proposesToDelete(_tableOf(core, 'Lisbon'), _thread)
          ..proposesToDelete(_tableOf(core, 'Porto'), 'thread-other'),
      );

      expectOne(find.text('scribe proposes a change'));
      expectOne(find.text('Deleted a row of “Lisbon”'));
      expectNone(find.text('Deleted a row of “Porto”'));

      await tap(tester, find.text('Allow'));
      expectOne(find.text('Allow this deletion?'));
      int rows() => chat.core.rowsOf(_tableOf(chat.core, 'Lisbon')).length;
      expect(rows(), 1);
      await tap(tester, find.widgetWithText(DangerButton, 'Allow'));

      expect(rows(), 0);
      expectNone(find.text('scribe proposes a change'));
      expectOne(find.text('Allowed · Deleted a row of “Lisbon”'));
    },
  );

  testWidgets('a proposed Page from a template says everything it brings and '
      'that nothing of it is switched on', (tester) async {
    final chat = await _chat(
      tester,
      before: (core) {
        BridgeApplied change(BridgeMutation mutation) =>
            core.now((bridge) => bridge.apply(mutation: mutation));
        final area = core.lisbon;
        final sprints = change(
          mutation(.createPage, area: area, text: 'Sprints'),
        ).page!;
        change(
          mutation(.createPage, area: area, parent: sprints, text: 'Plans'),
        );
        final template = change(
          mutation(
            .duplicatePage,
            page: sprints,
            on: true,
            copied: const BridgeCopied(pages: true, parts: []),
          ),
        ).page!;
        final plans = core
            .pagesOf(area)
            .singleWhere((page) => page.parent == template);
        core.allowScribe(_thread, role: canManage);
        for (final page in [
          {'title': 'Q1'},
          {'title': 'Q2', 'under': plans.id},
        ]) {
          core.agent(
            'page new',
            {...page, 'template': 'Ticket board'},
            thread: _thread,
            host: _here,
            profile: 'agent-scribe',
          );
        }
      },
    );

    expectOne(find.text('Make “Q1” from “Ticket board” in Lisbon?'));
    expectOne(
      find.text('Make “Q2” from “Ticket board” under “Plans” in Lisbon?'),
    );
    expectOne(find.text('It becomes part of the template “Sprints”.'));
    expect(find.text('Proposed by scribe'), findsNWidgets(2));
    expect(
      find.textContaining('Tickets with 7 fields, Epics with 4.'),
      findsNWidgets(2),
    );
    expect(
      find.textContaining('Assign a ticket. Only you can switch it on.'),
      findsNWidgets(2),
    );
    await tap(tester, find.text('Allow').first);
    final made = chat.core.pagesOf(chat.core.lisbon);
    expect(made.map((page) => page.title), contains('Q1'));
    expectNone(find.text('Make “Q1” from “Ticket board” in Lisbon?'));
    expect(
      chat.core.ask(.automations).automations.map((made) => made.on_),
      everyElement(isFalse),
    );
  });

  testWidgets('starting asks every App for its draft and runs none', (
    tester,
  ) async {
    final chat = await _chat(tester, before: (core) => core.drafts(_thread));
    expectOne(find.text('Apply as v2'));
    final asked = chat.core.asked.map((query) => query.kind);
    expect(asked, contains(BridgeQueryKind.appDraft));
    expect(asked, isNot(contains(BridgeQueryKind.app)));
  });

  testWidgets(
    'a proposed move is not approved while a thread works on its row',
    (tester) async {
      final chat = await _chat(
        tester,
        before: (core) =>
            core.proposesToMove(_tableOf(core, 'Lisbon'), 'Porto', _thread),
        threads: [threadOf('fix', title: 'Fix the export', running: true)],
      );
      final lisbon = _tableOf(chat.core, 'Lisbon');
      chat.core.answers['proposed_workers'] = [workerIn('fix', host: _here)];

      Future<void> allow() async {
        await tap(tester, find.text('Allow'));
        expectOne(find.text('Allow this move?'));
        await tap(tester, find.widgetWithText(DangerButton, 'Allow'));
      }

      await allow();
      expectOne(find.textContaining('The thread “Fix the export” on This Mac'));
      expectOne(find.widgetWithText(PrimaryButton, 'Open thread'));
      expect(chat.core.rowsOf(lisbon), hasLength(1));
      await tap(tester, find.text('Close'));

      chat.core.answers.remove('proposed_workers');
      await allow();
      expect(chat.core.rowsOf(lisbon), isEmpty);
    },
  );

  testWidgets(
    'Discard asks in the shared dialog, and Apply as v2 applies the draft as the next version',
    (tester) async {
      final chat = await _chat(tester, before: (core) => core.drafts(_thread));

      await tap(tester, find.text('Discard'));
      expectOne(find.text('Discard the draft?'));
      expect(chat.applied, isNot(contains(BridgeMutationKind.discardAppDraft)));
      await tap(tester, find.widgetWithText(DangerButton, 'Discard draft'));
      expect(chat.applied, contains(BridgeMutationKind.discardAppDraft));
      expectNone(find.text('Discard'));

      chat.core.drafts(_thread);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Apply as v2'));
      expectNone(find.text('Nothing is lost.'));
      expect(chat.core.applied.last.kind, BridgeMutationKind.applyAppDraft);
      expect(chat.core.applied.last.version, 2);
      expect(chat.core.applied.last.confirm, isFalse);
    },
  );

  testWidgets(
    'a thread shows only what was asked on its own agent host, although another host has a thread with the same ID',
    (tester) async {
      final chat = await _chat(
        tester,
        before: (core) => core
          ..asksToWork(_thread, host: '')
          ..proposesToDelete(_tableOf(core, 'Lisbon'), _thread, host: 'laptop')
          ..drafts(_thread, host: 'laptop')
          ..asksToWork(_thread, host: 'server'),
      );

      expectNone(find.textContaining('wants to work in your Workspace'));
      expectNone(find.textContaining('proposes a change'));
      expectNone(find.text('Discard'));

      chat.core.asksToWork(_thread);
      await tester.pumpAndSettle();
      expectOne(find.text('scribe wants to work in your Workspace'));
    },
  );

  testWidgets(
    'a request from another agent host is named without that host’s agent and opens its thread there',
    (tester) async {
      final chat = await _chat(tester);
      chat.core.asksToWork(_thread, host: 'laptop');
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
