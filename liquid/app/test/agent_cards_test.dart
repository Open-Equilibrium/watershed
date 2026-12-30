import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/database.dart';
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

BridgeField _field(
  String id,
  String name,
  BridgeFieldKind kind, {
  List<BridgeOption> options = const [],
  String? link,
}) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: options,
  formula: '',
  several: kind != .text,
  link: link,
);

BridgeRow _person(
  String id,
  String name,
  String phone, {
  List<String> labels = const [],
  List<String> owners = const [],
}) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(
      field: 'who',
      value: cell(.text, text: name),
    ),
    BridgeFieldCell(
      field: 'phone',
      value: cell(.text, text: phone),
    ),
    BridgeFieldCell(
      field: 'labels',
      value: BridgeCell(
        kind: .options,
        number: 0,
        checked: false,
        files: const [],
        links: const [],
        options: labels,
      ),
    ),
    BridgeFieldCell(
      field: 'owners',
      value: BridgeCell(
        kind: .links,
        number: 0,
        checked: false,
        files: const [],
        links: [for (final id in owners) BridgeLinkedRow(id: id, name: '')],
      ),
    ),
  ],
  computed: const [],
);

final _people = TablePart(
  [
    _person('jonas', 'Jonas', '06607'),
    _person(
      'mara',
      'Mara',
      '0660123',
      labels: ['print', 'urgent'],
      owners: ['jonas'],
    ),
    _person('nameless', '', '0431', owners: ['jonas', 'mara']),
    for (var at = 1; at <= 5; at++) _person('more $at', 'Person $at', '00$at'),
  ],
  hidden: 'people',
  name: 'People',
  fields: [
    _field('who', 'Name', .text),
    _field('phone', 'Phone', .text),
    _field(
      'labels',
      'Labels',
      .select,
      options: const [
        BridgeOption(id: 'print', name: 'Print', color: 1),
        BridgeOption(id: 'urgent', name: 'Urgent', color: 2),
      ],
    ),
    _field('owners', 'Owners', .link, link: 'people'),
  ],
);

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

  Object? scribe(String command, Map<String, Object?> args) => agent(
    command,
    args,
    thread: _thread,
    host: _here,
    profile: 'agent-scribe',
  );

  void renames(String table, String row, String name) => scribe('row set', {
    'table': table,
    'rows': [row],
    'set': ['Name=$name'],
  });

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
  List<Part> parts = const [],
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
      kit
        ..page = page
        ..core.addApp(page, 'Habits');
      unawaited(kit.add(parts));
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

  testWidgets('a thread is offered no Role above its agent’s own', (
    tester,
  ) async {
    await _chat(
      tester,
      before: (core) => core
        ..now(
          (bridge) => bridge.apply(
            mutation: mutation(
              .setAgentRole,
              agent: 'agent-scribe',
              role: canSuggest,
            ),
          ),
        )
        ..asksToWork(_thread),
    );
    await tap(tester, find.byKey(const Key('grant role')));
    expectOne(find.text('Can view'));
    expect(find.text('Can suggest'), findsWidgets);
    expectNone(find.text('Can edit'));
    expectNone(find.text('Can manage'));
  });

  for (final (card, before, answers, result) in [
    (
      'an access request',
      (CoreWorkspace core) => core.asksToWork(_thread),
      ['Deny', 'Allow'],
      'Allowed as Can edit · while this thread runs',
    ),
    (
      'a proposed change',
      (CoreWorkspace core) =>
          core.proposesToDelete(_tableOf(core, 'Lisbon'), _thread),
      ['Allow', 'Deny'],
      'Denied · Deleted a row of “Lisbon”',
    ),
  ]) {
    testWidgets('the keyboard reaches both answers of $card and gives one', (
      tester,
    ) async {
      await _chat(tester, before: before);
      for (final answer in answers) {
        await repeatOn(
          tester,
          find.ancestor(
            of: find.text(answer),
            matching: find.byWidgetPredicate(
              (shown) => shown is PrimaryButton || shown is SecondaryButton,
            ),
          ),
        );
        expectNone(find.textContaining(result));
      }
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expectOne(find.textContaining(result));
      if (card == 'an access request') {
        await repeatOn(tester, find.byKey(const Key('revoke grant')));
        expectNone(find.byType(ActionDialog));
      }
    });
  }

  testWidgets('a proposed change shows what it would change', (tester) async {
    final chat = await _chat(
      tester,
      parts: [TablePart(expenses)],
      before: (core) => core.allowScribe(_thread, role: canSuggest),
    );
    final table = _tableOf(chat.core, 'Expenses');
    chat.core.renames(table, chat.kit.id('r1'), 'Dinner');
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Dinner'));
    expectOne(find.textContaining('removed: Groceries'));
    await tap(tester, find.text('Allow'));
    expect([
      for (final row in chat.core.rowsOf(table))
        for (final BridgeFieldCell(:value) in row.cells) value.text,
    ], contains('Dinner'));
  });

  testWidgets('a proposed text shows which numbers are calculated', (
    tester,
  ) async {
    final chat = await _chat(
      tester,
      parts: const [TextPart('Spent x in May')],
      before: (core) => core.allowScribe(_thread, role: canSuggest),
    );
    final _Chat(kit: CoreKit(:page), :core) = chat;
    core.person({
      'EditSection': {
        'page': page,
        'block': core
            .viewsOf(page)
            .firstWhere((view) => view.kind == .section)
            .block,
        'edits': [
          {
            'Splice': {'at': 7, 'delete': 1, 'insert': ''},
          },
          {
            'Value': {'at': 7, 'formula': '40+2'},
          },
        ],
      },
    });
    final read = core.scribe('page read', {'page': page})! as Map;
    final line = LineSplitter.split(read['markdown'] as String)
        .firstWhere((line) => line.startsWith('Spent'));
    core.scribe('page edit', {
      'page': page,
      'version': read['version'],
      'text': jsonEncode([
        {'old': line, 'new': 'Spent 42 in May'},
      ]),
    });
    await tester.pumpAndSettle();
    expectOne(find.text('Spent 42 in May'));
    expectOne(find.text('Was: Spent 42, calculated in May'));
  });

  testWidgets('a long proposed change shows its rest on demand', (
    tester,
  ) async {
    final chat = await _chat(
      tester,
      parts: [_people],
      before: (core) => core.allowScribe(_thread, role: canSuggest),
    );
    chat.core.scribe('apply', {
      'DuplicateTable': {
        'page': chat.kit.page,
        'after': null,
        'table': chat.kit.id('people'),
        'name': 'Copy',
        'tabs': <Object>[],
      },
    });
    await tester.pumpAndSettle();
    expectNone(find.textContaining('Person 5'));
    await tap(tester, find.textContaining(RegExp(r'^Show \d+ more changes$')));
    expectOne(find.textContaining('Person 5'));
  });

  testWidgets(
    'a proposed change is read again only when what it changes has changed',
    (tester) async {
      final chat = await _chat(
        tester,
        parts: [TablePart(expenses), _people],
        before: (core) => core.allowScribe(_thread, role: canSuggest),
      );
      final CoreWorkspace(:called) = chat.core;
      int read() => called('proposed_changes').length;
      final table = _tableOf(chat.core, 'Expenses');
      chat.core.renames(table, chat.kit.id('r1'), 'Dinner');
      await tester.pumpAndSettle();
      expect(read(), 1);

      chat.core.renames(chat.kit.id('people'), chat.kit.id('mara'), 'Marta');
      await tester.pumpAndSettle();
      expectOne(find.textContaining('Marta'));
      expect(read(), 2);

      chat.core.person({
        'SetCell': {
          'block': table,
          'row': chat.kit.id('r1'),
          'field': chat.kit.id('name'),
          'value': {'Text': 'Brunch'},
        },
      });
      await tester.pumpAndSettle();
      expectOne(find.textContaining('removed: Brunch'));
      expect(read(), 3);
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

  testWidgets(
    'a change that would lose values names them, and Allow asks again when they have changed since',
    (tester) async {
      final chat = await _chat(
        tester,
        parts: [_people],
        before: (core) => core.allowScribe(_thread, role: canManage),
      );
      final CoreKit(:id) = chat.kit;
      final people = id('people');
      void proposes(String kind, String field, Map<String, Object?> change) =>
          chat.core.scribe('apply', {
            kind: {'block': people, 'field': id(field), ...change},
          });

      proposes('SetFieldSeveral', 'labels', {'several': false});
      await tester.pumpAndSettle();
      expectOne(find.text('“Labels” keeps one value. 1 row loses its others:'));
      expectOne(find.text('removed: Print, Urgent → added: Print'));
      await tap(tester, find.text('Deny'));

      proposes('SetFieldLink', 'owners', {'table': null});
      await tester.pumpAndSettle();
      expectOne(
        find.text(
          '“Owners” no longer links to its Table. 2 rows lose their links:',
        ),
      );
      expectOne(find.text('removed: Jonas → added: empty'));
      expectOne(find.text('Untitled'));
      await tap(tester, find.text('Deny'));

      proposes('SetFieldKind', 'phone', {'kind': 'Number', 'several': false});
      await tester.pumpAndSettle();
      expectOne(find.text('“Phone” becomes Number. 8 values change:'));
      expectOne(find.text('removed: 0660123 → added: 660123'));
      expectOne(find.text('and 3 more'));

      Finder asked(String text) => find.descendant(
        of: find.byType(DangerDialog),
        matching: find.text(text),
      );
      const since = 'The values have changed since you looked.';
      await tap(tester, find.text('Allow'));
      expectOne(asked('removed: 0660123 → added: 660123'));
      expectNone(asked(since));

      chat.core.person({
        'SetCell': {
          'block': people,
          'row': id('mara'),
          'field': id('phone'),
          'value': {'Text': '0660999'},
        },
      });
      await tap(tester, find.widgetWithText(DangerButton, 'Allow'));
      BridgeFieldKind kind() => chat.core
          .database(people)
          .fields
          .firstWhere((field) => field.id == id('phone'))
          .kind;
      expect(kind(), BridgeFieldKind.text);
      expectOne(asked(since));
      expectOne(asked('removed: 0660999 → added: 660999'));

      await tap(tester, find.widgetWithText(DangerButton, 'Allow'));
      expect(kind(), BridgeFieldKind.number);
      expectNone(find.byType(DangerDialog));
      expectOne(find.textContaining('Allowed · '));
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
