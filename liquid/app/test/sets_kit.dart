import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const everyday = BridgeHostSet(
  id: 'set-everyday',
  name: 'Everyday',
  skills: ['review-pr'],
  servers: ['playwright'],
);

const hiring = BridgeHostSet(
  id: 'set-hiring',
  name: 'Hiring',
  skills: ['budget-check', 'review-pr'],
  servers: ['playwright'],
);

BridgeSetEntry _entry(String name) =>
    BridgeSetEntry(name: name, id: 'id $name');

BridgeHostSets hostSetsOf({
  List<BridgeHostSet> sets = const [hiring, everyday],
  String? defaultSet = 'set-everyday',
}) => BridgeHostSets(
  defaultSet: defaultSet,
  sets: sets,
  skills: [_entry('review-pr'), _entry('budget-check'), _entry('standup')],
  servers: [_entry('playwright'), _entry('github')],
  liquidSkills: const ['liquid-workspace', 'liquid-tables', 'liquid-apps'],
);

const setSkills = ['review-pr', 'budget-check', 'standup'];

BridgeToolChanges changesOf({
  Map<String, bool> skills = const {},
  Map<String, bool> servers = const {},
}) => BridgeToolChanges(
  skills: [
    for (final MapEntry(:key, :value) in skills.entries)
      BridgeToolSwitch(name: key, enabled: value),
  ],
  servers: [
    for (final MapEntry(:key, :value) in servers.entries)
      BridgeToolSwitch(name: key, enabled: value),
  ],
);

BridgeThreadTools toolsOf({
  String? set,
  bool custom = false,
  BridgeToolChanges changes = noToolChanges,
  bool pending = false,
}) => BridgeThreadTools(
  kind: custom
      ? BridgeThreadSetKind.custom
      : set == null
      ? BridgeThreadSetKind.noSet
      : BridgeThreadSetKind.oneSet,
  setId: set,
  changes: changes,
  pending: pending,
);

BridgeAgent scoutOf({String? set = 'set-hiring', String thread = 'thread-1'}) {
  final agent = agentOf('hiring-scout', title: 'Hiring Scout', thread: thread);
  return BridgeAgent(
    id: agent.id,
    name: agent.name,
    title: agent.title,
    icon: agent.icon,
    named: agent.named,
    root: agent.root,
    model: agent.model,
    permissions: agent.permissions,
    memory: agent.memory,
    thread: agent.thread,
    threads: agent.threads,
    setId: set,
  );
}

class SetsHost extends FakeAgentHost {
  SetsHost({BridgeHostSets? sets, super.session}) {
    hostSets = sets ?? hostSetsOf();
  }

  final agentChoices = <BridgeSetChoice>[];

  @override
  Future<BridgeCatalog> catalog(
    String cwd,
    String instance, {
    BridgeSetChoice choice = defaultSet,
    BridgeToolChanges changes = noToolChanges,
  }) async {
    final id = choice.kind == BridgeSetChoiceKind.defaultSet
        ? hostSets?.defaultSet
        : choice.id;
    final on = {
      ...?hostSets?.sets.where((set) => set.id == id).firstOrNull?.skills,
    };
    for (final change in changes.skills) {
      change.enabled ? on.add(change.name) : on.remove(change.name);
    }
    return BridgeCatalog(
      commands: [
        for (final name in setSkills)
          if (on.contains(name))
            BridgeSlashCommand(name: name, description: 'Run $name'),
      ],
      skills: [
        for (final name in setSkills)
          if (on.contains(name))
            BridgeProviderSkill(name: name, description: 'About $name'),
      ],
    );
  }

  @override
  Future<BridgeAgent> agentStart(
    String root,
    BridgeModelChoice model,
    BridgePermissions permissions,
    String request, {
    required String thread,
    BridgeSetChoice choice = defaultSet,
  }) {
    agentChoices.add(choice);
    return super.agentStart(root, model, permissions, request, thread: thread);
  }
}

const wideWindow = Size(1600, 900);

Future<SessionState> showThread(
  WidgetTester tester,
  FakeAgentHost host, {
  String? open = 'thread-1',
  BridgeThreadTools? tools,
  Size size = wideWindow,
}) async {
  host.session.tools ??= tools;
  if (host.threadList.isEmpty) host.threadList = [threadOf('thread-1')];
  final state = SessionState(host)..chooseStartRoot(acmeRoot);
  addTearDown(state.dispose);
  await state.loadStart();
  if (open != null) await state.openThread(open, root: acmeRoot);
  await pumpApp(
    tester,
    AgentShell(state: state, parseDiff: parsePatch),
    size: size,
  );
  return state;
}

Finder get picker => find.byKey(const Key('capability set'));

Finder inPicker(String text) =>
    find.descendant(of: picker, matching: find.text(text));

Finder row(String label) => find.byKey(Key('set $label'));

Finder inRow(String label, Finder matching) =>
    find.descendant(of: row(label), matching: matching);

Finder toolSwitch(String name) => find.byKey(Key('switch $name'));

Future<void> typeInComposer(WidgetTester tester, String text) async {
  await tester.enterText(find.byKey(const Key('composer')), text);
  await tester.pumpAndSettle();
}

BridgeTurn runningTurn() => turnOf(1, status: BridgeTurnStatus.running);
