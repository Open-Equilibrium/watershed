import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../rust/api/handoff.dart' show BridgeConfigKind;
import 'sync_report.dart';

const liquidPrefix = 'liquid:';
const liquidFolder = '${liquidPrefix}defaults';
const liquidDefaults = 'liquid-defaults';
const liqId = '${liquidPrefix}cli/liq';

const liqCli = BridgeCliEntry(
  id: liqId,
  name: 'liq',
  command: 'liq',
  description: 'Reads and changes this Workspace.',
);

String liquidId(String skill, [String? file]) =>
    file == null ? '$liquidPrefix$skill' : '$liquidPrefix$skill/$file';

class CapabilityItem {
  const CapabilityItem({
    required this.id,
    required this.kind,
    required this.name,
    this.edited,
    this.skill,
    this.liquid,
    this.text,
    this.hostOnly = false,
  });

  final String id;
  final BridgeCapabilityKind kind;
  final String name;
  final BridgeCapabilityEdit? edited;
  final BridgeSkillEntry? skill;
  final BridgeSkill? liquid;
  final String? text;
  final bool hostOnly;

  bool get ours => liquid == null && !hostOnly;

  bool get page =>
      ours &&
      (kind == BridgeCapabilityKind.instruction ||
          kind == BridgeCapabilityKind.skill ||
          kind == BridgeCapabilityKind.skillPage);

  bool get inSets =>
      ours &&
      (kind == BridgeCapabilityKind.skill ||
          kind == BridgeCapabilityKind.mcpServer);

  String get fileName => name.split('/').last;

  String get title =>
      kind == BridgeCapabilityKind.mcpServer ? serverName(name) : fileName;
}

extension Catalog on BridgeCapabilityTree {
  CapabilityItem? find(String id) {
    for (final entry in [...instructions, ...mcpServers]) {
      if (entry.id == id) return _item(entry);
    }
    for (final skill in skills) {
      if (skill.id == id) {
        return CapabilityItem(
          id: skill.id,
          kind: BridgeCapabilityKind.skill,
          name: skill.name,
          edited: skill.edited,
          skill: skill,
        );
      }
      for (final file in skill.files) {
        if (file.id == id) return _item(file, skill: skill);
      }
    }
    for (final skill in liquidSkills) {
      if (liquidId(skill.name) == id) {
        return CapabilityItem(
          id: id,
          kind: BridgeCapabilityKind.skill,
          name: skill.name,
          liquid: skill,
          text: skillText(skill),
        );
      }
      for (final file in skill.files) {
        if (liquidId(skill.name, file.name) == id) {
          return CapabilityItem(
            id: id,
            kind: BridgeCapabilityKind.skillCode,
            name: file.name,
            liquid: skill,
            text: file.text,
          );
        }
      }
    }
    return null;
  }

  BridgeCapabilitySet? setOf(String? id) =>
      sets.where((set) => set.id == id).firstOrNull;

  BridgeCliEntry? cliOf(String? id) =>
      id == liqId ? liqCli : clis.where((cli) => cli.id == id).firstOrNull;

  List<BridgeCapabilitySet> setsWith(String entry) => [
    for (final set in sets)
      if (set.holds(entry)) set,
  ];

  List<(BridgeCapabilityFolder?, List<T>)> grouped<T>(
    BridgeFolderKind kind,
    List<T> entries,
    String? Function(T entry) folderOf,
  ) => [
    for (final folder in foldersOf(kind))
      (
        folder,
        [
          for (final entry in entries)
            if (folderOf(entry) == folder.id) entry,
        ],
      ),
    (
      null,
      [
        for (final entry in entries)
          if (folderOf(entry) == null) entry,
      ],
    ),
  ];

  String? folderOf(String id) => [
    for (final skill in skills)
      if (skill.id == id) skill.folder,
    for (final server in mcpServers)
      if (server.id == id) server.folder,
  ].firstOrNull;

  List<BridgeCapabilityFolder> foldersOf(BridgeFolderKind kind) => [
    for (final folder in folders)
      if (folder.kind == kind) folder,
  ];

  List<String> get order => [
    for (final set in sets) set.id,
    for (final entry in instructions) entry.id,
    for (final skill in skills) ...[
      skill.id,
      for (final file in skill.files) file.id,
    ],
    for (final entry in mcpServers) entry.id,
    for (final cli in clis) cli.id,
  ];
}

extension SetEntries on BridgeCapabilitySet {
  bool holds(String entry) =>
      skillIds.contains(entry) || serverIds.contains(entry);
}

CapabilityItem _item(BridgeCapabilityEntry entry, {BridgeSkillEntry? skill}) =>
    CapabilityItem(
      id: entry.id,
      kind: entry.kind,
      name: entry.name,
      edited: entry.edited,
      skill: skill,
    );

CapabilityItem hostOnlyItem(AreaItem item) => CapabilityItem(
  id: item.id,
  kind: switch (item.block.kind) {
    BridgeConfigKind.instruction => BridgeCapabilityKind.instruction,
    BridgeConfigKind.skill => BridgeCapabilityKind.skill,
    BridgeConfigKind.mcpServer => BridgeCapabilityKind.mcpServer,
  },
  name: item.name,
  hostOnly: true,
);

String? skillText(BridgeSkill skill) =>
    skill.files.where((file) => file.name == 'SKILL.md').firstOrNull?.text;

final _frontMatter = RegExp(r'^---\n([\s\S]*?)^---$', multiLine: true);
final _calledByName = RegExp(
  r'''^disable-model-invocation:\s*["']?true["']?\s*(#.*)?$''',
  multiLine: true,
  caseSensitive: false,
);
final _description = RegExp(r'^description:\s*(.+)$', multiLine: true);

String _headOf(BridgeSkill skill) =>
    _frontMatter.matchAsPrefix(skillText(skill) ?? '')?.group(1) ?? '';

String? liquidDescription(BridgeSkill skill) =>
    _description.firstMatch(_headOf(skill))?.group(1);

class SkillNotes {
  const SkillNotes({this.called = const {}, this.namedBy});

  factory SkillNotes.read(List<BridgeSkill> skills, List<BridgeCliEntry> clis) {
    final namedBy = <String, List<String>>{};
    final names = [for (final cli in clis) RegExp.escape(cli.name)]
      ..sort((a, b) => b.length.compareTo(a.length));
    final mention = RegExp('(?<![\\w.-])(?:${names.join('|')})(?![\\w-])');
    for (final skill in skills) {
      if (names.isEmpty) break;
      final found = {
        for (final file in skill.files)
          for (final match in mention.allMatches(file.text)) match[0]!,
      };
      for (final name in found) {
        (namedBy[name] ??= []).add(skill.name);
      }
    }
    return SkillNotes(
      called: {
        for (final skill in skills)
          if (_calledByName.hasMatch(_headOf(skill))) skill.name,
      },
      namedBy: namedBy,
    );
  }

  final Set<String> called;
  final Map<String, List<String>>? namedBy;

  String shown(String skill) => called.contains(skill) ? '/$skill' : skill;

  List<String>? naming(BridgeCliEntry cli) => switch (namedBy) {
    final read? => read[cli.name] ?? const [],
    null => null,
  };
}
