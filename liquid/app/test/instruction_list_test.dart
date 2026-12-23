import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'capabilities_kit.dart';
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

const _changed = 'Changed since this thread started';

BridgeInstructionSource _source(
  BridgeInstructionOrigin origin,
  String name, {
  bool changed = false,
}) => BridgeInstructionSource(origin: origin, name: name, changed: changed);

final _sources = [
  _source(.everyAgent, 'Code review', changed: true),
  _source(.everyAgent, 'Tone'),
  _source(.project, 'AGENTS.md'),
  _source(.agent, 'instructions.md'),
];

void main() {
  testWidgets("the panel lists an agent's instructions by origin and marks "
      'the changed one', (tester) async {
    final host = SetsHost()
      ..agentList = [scoutOf()]
      ..instructionsText = '# hiring-scout\n\nScreen applicants.\n';
    host.session.instructionSources = _sources;
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));

    final list = find.byKey(const Key('instruction list'));
    final shown = [
      for (final text in tester.widgetList<Text>(
        find.descendant(of: list, matching: find.byType(Text)),
      ))
        text.data,
    ];
    expect(shown, [
      'Instructions',
      'Every agent',
      'Code review',
      _changed,
      'Tone',
      'This project',
      'AGENTS.md',
      'This agent',
      'Edit',
      'Screen applicants.',
    ]);
    await tap(tester, find.text('This agent'));
    expectOne(find.byKey(const Key('agent-text')));
  });

  testWidgets('a thread without an agent lists its two origins, and one from '
      'before the upgrade carries no mark', (tester) async {
    final host = SetsHost();
    host.session.instructionSources = [_sources[1], _sources[2]];
    await showThread(tester, host, tools: toolsOf());
    expectOne(find.text('Every agent'));
    expectOne(find.text('This project'));
    expectNone(find.text('This agent'));
    expectNone(find.text(_changed));
  });

  testWidgets('a host without sets keeps the panel as it was', (tester) async {
    final host = FakeAgentHost()..agentList = [scoutOf()];
    host.session.instructionSources = _sources;
    await showThread(tester, host);
    expectNone(find.byKey(const Key('instruction list')));
    expectNone(find.text('Capability set'));
    expectOne(find.text('Instructions'));
  });

  testWidgets('a provider that gets no shared instructions is told', (
    tester,
  ) async {
    final host = SetsHost();
    host.session
      ..instructionSources = _sources.take(1).toList()
      ..chosen = const BridgeModelChoice(
        instance: 'cursor',
        model: 'auto',
        optionIds: [],
        values: [],
      );
    await showThread(tester, host, tools: toolsOf());
    expectOne(find.text('Claude Code and Codex only'));
  });

  group('a source opens', () {
    final kit = CapsKit();

    Future<SessionState> showIn(
      WidgetTester tester, {
      required bool followed,
    }) async {
      final core = CoreWorkspace();
      final host = SetsHost()
        ..threadList = [threadOf('thread-1')]
        ..follows = BridgeFollows(
          workspace: followed ? core.tree.area : 'another-workspace',
          name: 'Studio',
        );
      host.session
        ..tools = toolsOf()
        ..instructionSources = _sources.take(1).toList();
      final session = SessionState(host);
      await session.loadStart();
      await session.openThread('thread-1', root: acmeRoot);
      await kit.show(tester, open: false, session: session, on: core);
      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      return session;
    }

    testWidgets('in the Capabilities the host follows', (tester) async {
      await showIn(tester, followed: true);
      await tap(tester, find.text('Code review'));
      expectOne(find.byKey(const Key('capability header')));
    });

    testWidgets('only there: another Workspace may hold another one of that '
        'name', (tester) async {
      await showIn(tester, followed: false);
      await tap(tester, find.text('Code review'));
      expectNone(find.byKey(const Key('capability header')));
    });
  });

  testWidgets("the agent card names the agent's set and Change hands it "
      'another', (tester) async {
    final host = SetsHost()..agentList = [scoutOf()];
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    final card = find.byKey(const Key('agent capability set'));
    expectOne(find.descendant(of: card, matching: find.text('Hiring')));
    await tap(tester, card);
    expectNone(find.text('Adjust for this thread…'));
    expectOne(find.text('Applies to Hiring Scout from the next message.'));
    await tap(tester, row('Everyday'));
    expect(
      host.calls,
      contains(
        'agent update agent-hiring-scout rename=null model=null '
        'permissions=null set=set-everyday',
      ),
    );
    expectOne(find.descendant(of: card, matching: find.text('Everyday')));
  });

  testWidgets('an agent whose set was deleted has No set checked', (
    tester,
  ) async {
    final host = SetsHost()..agentList = [scoutOf(set: 'set-gone')];
    await showThread(tester, host, tools: toolsOf());
    await tap(tester, find.byKey(const Key('agent capability set')));
    expectOne(inRow('No set', find.byIcon(LucideIcons.check)));
  });

  testWidgets('the Name row shows the round agent icon', (tester) async {
    final host = SetsHost()..agentList = [scoutOf()];
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    expectOne(
      find.descendant(
        of: find.byKey(const Key('agent icon')),
        matching: find.byType(AgentIcon),
      ),
    );
  });
}
