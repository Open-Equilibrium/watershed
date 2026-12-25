import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'shared_state.dart';

Finder inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

Finder get areaHeader => find.byKey(const Key('capability header'));

Finder get moreActions =>
    find.descendant(of: areaHeader, matching: find.byTooltip('More actions'));

Finder field(String label) => find.byKey(Key('$label field'));

String metaOf(WidgetTester tester, [String line = 'meta']) => tester
    .widget<Text>(find.byKey(Key('capability $line')))
    .textSpan!
    .toPlainText();

Finder inCommandCenter(Finder matching) => find.descendant(
  of: find.byKey(const Key('command center')),
  matching: matching,
);

Future<void> searchCommandCenter(WidgetTester tester, String text) async {
  await tester.enterText(inCommandCenter(find.byType(TextField)), text);
  await tester.pump(const Duration(milliseconds: 300));
  await tester.pumpAndSettle();
}

Matcher editedByYou(String line) =>
    matches(RegExp('^${RegExp.escape(line)} · edited \\d\\d:\\d\\d by you\$'));

const _reads = {
  'capabilities',
  'capabilities_code_reviews',
  'capabilities_code_text',
  'capabilities_export',
  'capabilities_for_host',
  'capabilities_unknown_sets',
  'capabilities_untouched',
};

extension Capabilities on CoreWorkspace {
  BridgeCapabilityTree get tree => now((bridge) => bridge.capabilities());

  List<String> get changes => [
    for (final call in calls)
      if (call.name.startsWith('capabilities_') && !_reads.contains(call.name))
        call.name,
  ];

  String idOf(String name) {
    final tree = this.tree;
    return [
      for (final entry in [
        ...tree.instructions,
        ...tree.mcpServers,
        for (final skill in tree.skills) ...skill.files,
      ])
        if (entry.name == name) entry.id,
      for (final skill in tree.skills)
        if (skill.name == name) skill.id,
    ].single;
  }

  BridgeSkillEntry skillNamed(String name) =>
      tree.skills.singleWhere((skill) => skill.name == name);

  BridgeCapabilitySet setNamed(String name) =>
      tree.sets.singleWhere((set) => set.name == name);

  String codeOf(String name) =>
      now((bridge) => bridge.capabilitiesCodeText(code: idOf(name)));

  void setCode(String name, String text) => now(
    (bridge) => bridge.capabilitiesSetCodeText(code: idOf(name), text: text),
  );

  void writeInto(String name, String text) {
    final page = idOf(name);
    final added = now(
      (bridge) => bridge.apply(
        mutation: mutation(.addSection, page: page, text: ''),
      ),
    );
    now(
      (bridge) => bridge.apply(
        mutation: mutation(
          .pasteMarkdown,
          page: page,
          view: added.view,
          at: 1,
          text: text,
        ),
      ),
    );
  }

  void addServer(String name, {bool url = false}) =>
      now((bridge) => bridge.capabilitiesNewMcpServer(name: name, url: url));

  String addSkill(String name, String description) => now(
    (bridge) => bridge.capabilitiesNewSkill(
      name: name,
      description: description,
      byName: false,
    ),
  );

  void addCli(String name, String command, String description) => now(
    (bridge) => bridge.capabilitiesNewCli(
      name: name,
      command: command,
      description: description,
    ),
  );

  void switchOn(String item, {required String set}) => now(
    (bridge) => bridge.capabilitiesSwitchInSet(
      setId: setNamed(set).id,
      item: idOf(item),
      enabled: true,
    ),
  );

  void seed() {
    now((bridge) => bridge.capabilities());
    for (final name in ['Writing style', 'Code review', 'General']) {
      final id = now((bridge) => bridge.capabilitiesNewInstruction());
      now((bridge) => bridge.capabilitiesRename(item: id, name: name));
    }
    final skill = addSkill('budget-check', 'Flags a milestone over budget.');
    for (final path in ['scripts/budget_check.py', 'reference.md']) {
      now(
        (bridge) => bridge.capabilitiesAddSkillFile(skill: skill, path: path),
      );
    }
    setCode('scripts/budget_check.py', 'import sys\n');
    addSkill('release-notes', 'Notes.');
    addServer('github');
    addServer('calendar', url: true);
  }

  void seedSets() {
    for (final name in ['Hiring', 'Everyday']) {
      now((bridge) => bridge.capabilitiesNewSet(name: name));
      switchOn('budget-check', set: name);
    }
    now(
      (bridge) =>
          bridge.capabilitiesSetDefaultSet(setId: setNamed('Everyday').id),
    );
  }
}

class CapsKit() {
  late CoreWorkspace core;
  late WorkspaceState workspace;
  late CapabilitiesState caps;

  Future<void> show(
    WidgetTester tester, {
    CapabilitySeams seams = const CapabilitySeams(),
    Brightness brightness = .light,
    Size size = const Size(1400, 900),
    void Function(CoreWorkspace core)? arrange,
    bool seed = true,
    bool open = true,
    SessionState? session,
    CoreWorkspace? on,
  }) async {
    await sizeWindow(tester, size);
    core = on ?? CoreWorkspace();
    if (seed) core.seed();
    arrange?.call(core);
    workspace = WorkspaceState(core.bridge);
    workspace.open.value = await workspace.start();
    caps = CapabilitiesState(core.bridge, workspace, seams: seams);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(brightness),
        home: AgentShell(
          state: session ?? SessionState(null),
          workspace: workspace,
          capabilities: caps,
        ),
      ),
    );
    await tester.pumpAndSettle();
    addTearDown(workspace.dispose);
    addTearDown(caps.dispose);
    if (open) {
      await tester.tap(find.byTooltip('Capabilities'));
      await tester.pumpAndSettle();
    }
  }
}
