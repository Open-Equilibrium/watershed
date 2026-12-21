import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';

const capsArea = 'capsarea00000000';

BridgeCapabilityEdit byMara([int? at]) => BridgeCapabilityEdit(
  actor: const BridgeActor(
    kind: BridgeActorKind.person,
    id: 'mara',
    person: 'Mara',
  ),
  at:
      at ??
      DateTime.now().copyWith(hour: 11, minute: 20).millisecondsSinceEpoch,
);

class _Skill {
  _Skill(this.description);

  String description;
  final files = <String, String>{};
}

class FakeCapabilities implements LiquidWorkspace {
  FakeCapabilities(this.fake) {
    fake.pages[capsArea] = [];
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);

  @override
  Stream<BridgeChange> subscribe({
    required int subscription,
    required BridgeResource resource,
  }) => fake.subscribe(subscription: subscription, resource: resource);

  @override
  Future<void> close({required int subscription}) =>
      fake.close(subscription: subscription);

  final FakeWorkspace fake;
  final calls = <String>[];
  final edited = <String, BridgeCapabilityEdit>{};
  final skills = <String, _Skill>{};
  final mcp = <String, String>{};
  final githubLinks = <String>[];
  final code = <String, String>{};
  final codePaths = <String, String>{};
  final liquid = <BridgeSkill>[
    for (final name in ['liquid-apps', 'liquid-tables', 'liquid-workspace'])
      BridgeSkill(
        name: name,
        files: [BridgeCapabilityText(name: 'SKILL.md', text: '# $name')],
      ),
  ];
  var _ids = 0;

  String _id() => 'cap${(++_ids).toString().padLeft(13, '0')}';

  List<BridgePage> get _pages => fake.pages[capsArea]!;

  String _title(String id) => _pages.firstWhere((page) => page.id == id).title;

  Future<String> _page(String title, {String? parent}) async =>
      (await fake.apply(
        mutation: mutation(
          BridgeMutationKind.createPage,
          area: capsArea,
          parent: parent,
          text: title,
        ),
      )).page!;

  Future<void> seed() async {
    for (final name in ['Writing style', 'Code review', 'General']) {
      final id = await capabilitiesNewInstruction();
      await capabilitiesRename(item: id, name: name);
    }
    final skill = await capabilitiesNewSkill(
      name: 'budget-check',
      description: 'Flags a milestone over budget.',
    );
    final script = await capabilitiesAddSkillFile(
      skill: skill,
      path: 'scripts/budget_check.py',
    );
    code[script] = 'import sys\n';
    await capabilitiesAddSkillFile(skill: skill, path: 'reference.md');
    await capabilitiesNewSkill(name: 'release-notes', description: 'Notes.');
    await capabilitiesNewMcpServer(name: 'github', url: false);
    await capabilitiesNewMcpServer(name: 'calendar', url: true);
    for (final page in _pages) {
      edited[page.id] = byMara();
    }
    for (final id in code.keys) {
      edited[id] = byMara();
    }
    calls.clear();
  }

  String idOf(String name) => switch (_pages
      .where((page) => page.title == name)
      .firstOrNull) {
    final page? => page.id,
    null => [
      ...mcp.entries.where((entry) => entry.value == name).map((e) => e.key),
      ...codePaths.entries
          .where((entry) => entry.value == name)
          .map((e) => e.key),
    ].single,
  };

  @override
  Future<BridgeCapabilityTree> capabilities() async {
    BridgeCapabilityEntry entry(
      String id,
      BridgeCapabilityKind kind,
      String name,
    ) => BridgeCapabilityEntry(
      id: id,
      kind: kind,
      name: name,
      edited: edited[id],
    );
    final instructions = [
      for (final page in _pages)
        if (page.parent == null && !skills.containsKey(page.id))
          entry(page.id, BridgeCapabilityKind.instruction, page.title),
    ]..sort((a, b) => a.name.compareTo(b.name));
    final skillList = [
      for (final MapEntry(key: id, value: skill) in skills.entries)
        BridgeSkillEntry(
          id: id,
          name: _title(id),
          description: skill.description,
          edited: edited[id],
          files: [
            for (final MapEntry(key: file, value: path) in skill.files.entries)
              entry(
                file,
                path.endsWith('.md')
                    ? BridgeCapabilityKind.skillPage
                    : BridgeCapabilityKind.skillCode,
                path.endsWith('.md') ? _title(file) : path,
              ),
          ]..sort((a, b) => a.name.compareTo(b.name)),
        ),
    ]..sort((a, b) => a.name.compareTo(b.name));
    final servers = [
      for (final MapEntry(key: id, value: name) in mcp.entries)
        entry(id, BridgeCapabilityKind.mcpServer, name),
    ]..sort((a, b) => a.name.compareTo(b.name));
    return BridgeCapabilityTree(
      area: capsArea,
      instructions: instructions,
      skills: skillList,
      mcpServers: servers,
      liquidSkills: liquid,
      githubLinks: githubLinks,
      sets: const [],
      clis: const [],
      folders: const [],
    );
  }

  @override
  Future<String> capabilitiesNewInstruction({String? id}) async {
    calls.add('new instruction');
    final taken = {for (final page in _pages) page.title};
    var title = 'Untitled';
    for (var n = 2; taken.contains(title); n++) {
      title = 'Untitled $n';
    }
    return _page(title);
  }

  @override
  Future<String> capabilitiesNewSkill({
    required String name,
    required String description,
    String? id,
  }) async {
    calls.add('new skill $name: $description');
    final page = await _page(name);
    skills[page] = _Skill(description);
    return page;
  }

  @override
  Future<String> capabilitiesAddSkillFile({
    required String skill,
    required String path,
    String? id,
  }) async {
    calls.add('add file $path to ${_title(skill)}');
    final file = path.endsWith('.md')
        ? await _page(path, parent: skill)
        : _id();
    if (!path.endsWith('.md')) {
      code[file] = '';
      codePaths[file] = path;
    }
    skills[skill]!.files[file] = path;
    return file;
  }

  @override
  Future<String> capabilitiesNewMcpServer({
    required String name,
    required bool url,
    String? id,
  }) async {
    calls.add('new MCP server $name ${url ? 'URL' : 'Command'}');
    final server = _id();
    mcp[server] = '$name.json';
    code[server] = url ? '{"url": ""}' : '{"command": ""}';
    return server;
  }

  @override
  Future<void> capabilitiesRename({
    required String item,
    required String name,
  }) async {
    calls.add('rename $item $name');
    if (mcp.containsKey(item)) {
      mcp[item] = '$name.json';
      return;
    }
    if (codePaths.containsKey(item)) {
      codePaths[item] = name;
      for (final skill in skills.values) {
        if (skill.files.containsKey(item)) skill.files[item] = name;
      }
      return;
    }
    if (_pages.any(
      (page) => page.id != item && page.parent == null && page.title == name,
    )) {
      throw 'Another instruction has that name.';
    }
    await fake.apply(
      mutation: mutation(BridgeMutationKind.renamePage, page: item, text: name),
    );
  }

  @override
  Future<void> capabilitiesDelete({required String item}) async {
    calls.add('delete $item');
    mcp.remove(item);
    code.remove(item);
    codePaths.remove(item);
    skills.remove(item);
    for (final skill in skills.values) {
      skill.files.remove(item);
    }
    if (_pages.any((page) => page.id == item)) {
      await fake.apply(
        mutation: mutation(BridgeMutationKind.deletePage, page: item),
      );
    }
  }

  @override
  Future<List<BridgeCodeReview>> capabilitiesCodeReviews() =>
      fake.capabilitiesCodeReviews();

  @override
  Future<String> capabilitiesCodeText({required String code}) async =>
      this.code[code]!;

  @override
  Future<void> capabilitiesSetCodeText({
    required String code,
    required String text,
  }) async {
    calls.add('set code $code');
    this.code[code] = text;
  }

  @override
  Future<BridgeCapabilities> capabilitiesExport() async => BridgeCapabilities(
    instructions: [
      for (final page in _pages)
        if (page.parent == null && !skills.containsKey(page.id))
          BridgeCapabilityText(name: page.title, text: ''),
    ],
    skills: [
      for (final MapEntry(key: id, value: skill) in skills.entries)
        BridgeSkill(
          name: _title(id),
          files: [
            BridgeCapabilityText(name: 'SKILL.md', text: skill.description),
            for (final MapEntry(key: file, value: path) in skill.files.entries)
              if (code[file] case final text?)
                BridgeCapabilityText(name: path, text: text),
          ],
        ),
    ],
    mcpServers: [
      for (final MapEntry(key: id, value: name) in mcp.entries)
        BridgeCapabilityText(
          name: name.substring(0, name.length - 5),
          text: code[id]!,
        ),
    ],
  );

  @override
  Future<void> capabilitiesTakeOver({
    required String host,
    required BridgeBlockReport block,
  }) async {
    calls.add('take over ${block.name} from $host');
    final name = '${block.name}.json';
    final id =
        mcp.entries.where((entry) => entry.value == name).firstOrNull?.key ??
        _id();
    mcp[id] = name;
    code[id] = block.hostText!;
    edited[id] = byMara(DateTime.now().millisecondsSinceEpoch);
    fake.announce(const BridgeResource(kind: BridgeResourceKind.capabilities));
  }

  @override
  Future<void> capabilitiesImport({
    required String host,
    required BridgeCapabilities desired,
  }) async {
    calls.add('import from $host');
    if (_pages.isNotEmpty || skills.isNotEmpty || mcp.isNotEmpty) {
      throw 'Capabilities already hold instructions, skills or MCP servers.';
    }
    for (final server in desired.mcpServers) {
      final id = await capabilitiesNewMcpServer(name: server.name, url: false);
      code[id] = server.text;
    }
    Future<void>.delayed(
      const Duration(milliseconds: 200),
      () => fake.announce(
        const BridgeResource(kind: BridgeResourceKind.capabilities),
      ),
    );
  }

  @override
  Future<void> capabilitiesSetDescription({
    required String skill,
    required String description,
  }) async {
    calls.add('describe ${_title(skill)}: $description');
    skills[skill]!.description = description;
  }
}

class CapsKit {
  late FakeWorkspace fake;
  late FakeCapabilities api;
  late WorkspaceState workspace;
  late CapabilitiesState caps;

  Future<void> show(
    WidgetTester tester, {
    CapabilitySeams seams = const CapabilitySeams(),
    bool seed = true,
    bool open = true,
    SessionState? session,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    fake = FakeWorkspace();
    api = FakeCapabilities(fake);
    if (seed) await api.seed();
    workspace = WorkspaceState(fake);
    workspace.open.value = await workspace.start();
    caps = CapabilitiesState(api, workspace, seams: seams);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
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
