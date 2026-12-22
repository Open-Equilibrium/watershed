import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';

const _byName = 'disable-model-invocation: true\n';
const capsArea = 'capsarea00000000';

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

final _pinned = RegExp(r'(?:@|==)(\d[\w.-]*)');

class _Skill {
  _Skill(this.description);

  String description;
  String frontMatter = '';
  String body = '';
  final files = <String, String>{};

  String get text => '---\ndescription: $description\n$frontMatter---\n\n$body';
}

class FakeSet {
  FakeSet(this.name);

  String name;
  final entries = <String>{};
  final tools = <String, BridgeToolChoice>{};
}

typedef FakeCli = ({String name, String command, String description});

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
  final skipped = <String, String>{};
  final githubLinks = <String>[];
  bool started = false;
  final sets = <String, FakeSet>{};
  final clis = <String, FakeCli>{};
  final folders = <String, ({BridgeFolderKind kind, String name})>{};
  final placed = <String, String>{};
  String? defaultSet;
  Object? writeError;
  int exports = 0;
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
      byName: false,
    );
    final script = await capabilitiesAddSkillFile(
      skill: skill,
      path: 'scripts/budget_check.py',
    );
    code[script] = 'import sys\n';
    await capabilitiesAddSkillFile(skill: skill, path: 'reference.md');
    await capabilitiesNewSkill(
      name: 'release-notes',
      description: 'Notes.',
      byName: false,
    );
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

  Future<void> seedSets() async {
    final hiring = await capabilitiesNewSet(name: 'Hiring');
    final everyday = await capabilitiesNewSet(name: 'Everyday');
    for (final set in [hiring, everyday]) {
      await capabilitiesSwitchInSet(
        setId: set,
        item: idOf('budget-check'),
        enabled: true,
      );
    }
    await capabilitiesSetDefaultSet(setId: everyday);
    calls.clear();
  }

  String setNamed(String name) =>
      sets.entries.firstWhere((entry) => entry.value.name == name).key;

  _Skill _skillNamed(String name) => skills[idOf(name)]!;

  void write(String skill, String body) => _skillNamed(skill).body = body;

  void callByName(String skill) => _skillNamed(skill).frontMatter = _byName;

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
      folder: placed[id],
      fixedVersion: mcp.containsKey(id)
          ? _pinned.firstMatch(code[id] ?? '')?.group(1)
          : null,
      skippedVersion: skipped[id],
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
          byName: skill.frontMatter.isNotEmpty,
          edited: edited[id],
          folder: placed[id],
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
      started: started,
      sets: [
        for (final MapEntry(key: id, value: set) in sets.entries)
          BridgeCapabilitySet(
            id: id,
            name: set.name,
            skillIds: [...set.entries.where(skills.containsKey)],
            serverIds: [...set.entries.where(mcp.containsKey)],
            tools: [
              for (final choice in set.tools.values)
                if (set.entries.contains(choice.server)) choice,
            ],
            edited: edited[id],
          ),
      ],
      defaultSet: defaultSet,
      clis: [
        for (final MapEntry(key: id, value: cli) in clis.entries)
          BridgeCliEntry(
            id: id,
            name: cli.name,
            command: cli.command,
            description: cli.description,
            edited: edited[id],
            folder: placed[id],
          ),
      ],
      folders: [
        for (final MapEntry(key: id, value: folder) in folders.entries)
          BridgeCapabilityFolder(id: id, kind: folder.kind, name: folder.name),
      ],
    );
  }

  @override
  Future<String> capabilitiesNewSet({required String name}) async {
    calls.add('new set $name');
    final set = _id();
    sets[set] = FakeSet(name);
    return set;
  }

  @override
  Future<void> capabilitiesRenameSet({
    required String setId,
    required String name,
  }) async {
    calls.add('rename set ${sets[setId]!.name} $name');
    sets[setId]!.name = name;
  }

  @override
  Future<void> capabilitiesDeleteSet({required String setId}) async {
    calls.add('delete set ${sets.remove(setId)!.name}');
    if (defaultSet == setId) defaultSet = null;
  }

  @override
  Future<void> capabilitiesSwitchInSet({
    required String setId,
    required String item,
    required bool enabled,
  }) async {
    final set = sets[setId]!;
    calls.add('${enabled ? 'on' : 'off'} $item in ${set.name}');
    enabled ? set.entries.add(item) : set.entries.remove(item);
  }

  @override
  Future<void> capabilitiesSetTools({
    required String setId,
    required BridgeToolChoice choice,
  }) async {
    final set = sets[setId]!;
    final on = [
      for (final tool in choice.tools)
        if (tool.enabled) tool.name,
    ];
    calls.add('tools ${choice.mode.name} $on in ${set.name}');
    choice.mode == BridgeToolMode.all
        ? set.tools.remove(choice.server)
        : set.tools[choice.server] = choice;
  }

  @override
  Future<void> capabilitiesSetDefaultSet({String? setId}) async {
    calls.add('default set ${sets[setId]?.name}');
    defaultSet = setId;
  }

  @override
  Future<String> capabilitiesNewCli({
    required String name,
    required String command,
    required String description,
  }) async {
    calls.add('new CLI $name: $command');
    final cli = _id();
    clis[cli] = (name: name, command: command, description: description);
    return cli;
  }

  @override
  Future<void> capabilitiesEditCli({
    required String cli,
    required String name,
    required String command,
    required String description,
  }) async {
    calls.add('edit CLI $name: $command');
    clis[cli] = (name: name, command: command, description: description);
  }

  @override
  Future<void> capabilitiesDeleteCli({required String cli}) async {
    calls.add('delete CLI ${clis.remove(cli)!.name}');
  }

  @override
  Future<String> capabilitiesNewFolder({
    required BridgeFolderKind kind,
    required String name,
  }) async {
    calls.add('new folder $name for ${kind.name}');
    final folder = _id();
    folders[folder] = (kind: kind, name: name);
    return folder;
  }

  @override
  Future<void> capabilitiesRenameFolder({
    required String folder,
    required String name,
  }) async {
    calls.add('rename folder $name');
    folders[folder] = (kind: folders[folder]!.kind, name: name);
  }

  @override
  Future<void> capabilitiesDeleteFolder({required String folder}) async {
    calls.add('delete folder ${folders.remove(folder)!.name}');
    placed.removeWhere((_, held) => held == folder);
  }

  @override
  Future<void> capabilitiesMoveToFolder({
    required String item,
    required BridgeFolderKind kind,
    String? folder,
  }) async {
    calls.add('move $item to ${folders[folder]?.name}');
    folder == null ? placed.remove(item) : placed[item] = folder;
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
    required bool byName,
    String? id,
  }) async {
    calls.add('new skill $name: $description');
    final page = await _page(name);
    skills[page] = _Skill(description);
    if (byName) callByName(name);
    return page;
  }

  @override
  Future<void> capabilitiesSetByName({
    required String skill,
    required bool byName,
  }) async {
    calls.add('${_title(skill)} ${byName ? 'by name' : 'when needed'}');
    skills[skill]!.frontMatter = byName ? _byName : '';
  }

  @override
  Future<void> capabilitiesSkipVersion({
    required String server,
    required String version,
  }) async {
    calls.add('skip $version of ${mcp[server]}');
    skipped[server] = version;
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
    code[server] = url
        ? '{"url": "https://", "headers": {}}'
        : '{"command": "", "args": [], "env": {}}';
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
    for (final set in sets.values) {
      set.entries.remove(item);
    }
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
    if (writeError case final error?) throw error;
    calls.add('set code $code');
    this.code[code] = text;
  }

  @override
  Future<BridgeCapabilities> capabilitiesExport() async {
    exports++;
    return _exported();
  }

  BridgeCapabilities _exported() => BridgeCapabilities(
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
            BridgeCapabilityText(name: 'SKILL.md', text: skill.text),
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
  Future<String?> capabilitiesTakeOver({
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
    return null;
  }

  @override
  Future<bool> capabilitiesUntouched() async =>
      _pages.isEmpty && skills.isEmpty && mcp.isEmpty;

  @override
  Future<BridgeForHost> capabilitiesForHost({
    required List<BridgeBlock> held,
    BridgeSent? sent,
    required BridgeSent sending,
    required List<BridgeBlock> overwritten,
  }) async => BridgeForHost(
    leave: [
      for (final block in held)
        if (!sending.blocks.any((entry) => entry.block == block)) block,
    ],
    sent: const BridgeSent(workspace: 'area', blocks: [], own: [], taken: []),
  );

  @override
  Future<BridgeTakenOver> capabilitiesAddSets({
    required String host,
    required BridgeCapabilities desired,
  }) async => throw UnimplementedError();

  @override
  Future<void> capabilitiesStartEmpty() async {
    started = true;
    fake.announce(const BridgeResource(kind: BridgeResourceKind.capabilities));
  }

  @override
  Future<BridgeTakenOver> capabilitiesImport({
    required String host,
    required BridgeCapabilities desired,
  }) async {
    calls.add('import from $host');
    if (_pages.isNotEmpty || skills.isNotEmpty || mcp.isNotEmpty) {
      throw 'Capabilities already hold instructions, skills or MCP servers.';
    }
    final created = <BridgeSentBlock>[];
    for (final server in desired.mcpServers) {
      final id = await capabilitiesNewMcpServer(name: server.name, url: false);
      code[id] = server.text;
      created.add(
        BridgeSentBlock(
          block: BridgeBlock(
            kind: BridgeConfigKind.mcpServer,
            name: server.name,
          ),
          id: id,
        ),
      );
    }
    Future<void>.delayed(
      const Duration(milliseconds: 200),
      () => fake.announce(
        const BridgeResource(kind: BridgeResourceKind.capabilities),
      ),
    );
    return BridgeTakenOver(created: created, left: const []);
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
    Brightness brightness = Brightness.light,
    Size size = const Size(1400, 900),
    Future<void> Function(FakeCapabilities api)? arrange,
    bool seed = true,
    bool open = true,
    SessionState? session,
  }) async {
    await tester.binding.setSurfaceSize(size);
    fake = FakeWorkspace();
    api = FakeCapabilities(fake);
    if (seed) await api.seed();
    await arrange?.call(api);
    workspace = WorkspaceState(fake);
    workspace.open.value = await workspace.start();
    caps = CapabilitiesState(api, workspace, seams: seams);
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
