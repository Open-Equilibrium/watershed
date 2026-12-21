import 'package:flutter/widgets.dart';

import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../rust/api/handoff.dart' show BridgeConfigKind;
import '../theme/icons.dart';
import 'area_meta.dart' show changesToReview;
import 'area_state.dart';
import 'glyphs.dart';
import 'sync_report.dart';

class CapabilityRow {
  const CapabilityRow({
    required this.id,
    required this.name,
    required this.label,
    this.depth = 0,
    this.icon,
    this.unfolds = false,
    this.folder = false,
    this.open = false,
    this.parent,
    this.note,
    this.mark,
    this.changes = 0,
    this.pale = false,
  });

  final String id;
  final String name;
  final String label;
  final int depth;
  final IconData? icon;
  final bool unfolds;
  final bool folder;
  final bool open;
  final String? parent;
  final String? note;
  final String? mark;
  final int changes;
  final bool pale;
}

String? cliNote(BridgeCliEntry cli, SkillNotes notes) =>
    switch (notes.naming(cli)) {
      _ when cli.id == liqId => 'reaches this Workspace',
      null => null,
      [] => 'no skill',
      [final one] => 'named by $one',
      final several => 'named by ${several.length} skills',
    };

class CapabilityRows {
  CapabilityRows(this.caps, this.tree) : _notes = caps.notes.value;

  final CapabilitiesState caps;
  final BridgeCapabilityTree tree;
  final SkillNotes _notes;

  late final List<CapabilityRow> sets = [
    for (final set in tree.sets)
      CapabilityRow(
        id: set.id,
        name: set.name,
        label: [
          set.name,
          'capability set',
          if (set.id == tree.defaultSet) 'Default',
        ].join(', '),
        icon: CapabilityGlyphs.set,
        note: set.id == tree.defaultSet ? 'Default' : null,
      ),
  ];

  late final List<CapabilityRow> instructions = [
    for (final entry in tree.instructions)
      _entry(entry, LucideIcons.fileText, 0, null),
    ..._hostOnly(BridgeConfigKind.instruction, LucideIcons.fileText),
  ];

  late final List<CapabilityRow> skills = [
    if (tree.liquidSkills.isNotEmpty) ...[
      _folder(liquidFolder, liquidDefaults),
      if (caps.isOpen(liquidFolder, folder: true))
        for (final skill in tree.liquidSkills) ..._liquidSkill(skill),
    ],
    ..._grouped(
      BridgeFolderKind.skill,
      tree.skills,
      (skill) => skill.folder,
      _skill,
      (skill) => skill.id,
    ),
    ..._hostOnly(BridgeConfigKind.skill, null),
  ];

  late final List<CapabilityRow> servers = [
    ..._grouped(
      BridgeFolderKind.mcpServer,
      tree.mcpServers,
      (entry) => entry.folder,
      (entry, depth, parent) => [
        _entry(entry, CapabilityGlyphs.server, depth, parent),
      ],
      (entry) => entry.id,
    ),
    ..._hostOnly(BridgeConfigKind.mcpServer, CapabilityGlyphs.server),
  ];

  late final List<CapabilityRow> clis = [
    ..._cli(liqCli, 0, null),
    ..._grouped(
      BridgeFolderKind.cli,
      tree.clis,
      (cli) => cli.folder,
      _cli,
      (cli) => cli.id,
    ),
  ];

  List<CapabilityRow> get all => [
    ...sets,
    ...instructions,
    ...skills,
    ...servers,
    ...clis,
  ];

  String _marked(String id, String label) => [
    label,
    ?caps.seams.rowMark(id)?.toLowerCase(),
    ?_toReview(caps.seams.changeCount(id)),
  ].join(', ');

  String? _toReview(int changes) =>
      changes == 0 ? null : changesToReview(changes);

  String _state(bool open) => open ? 'expanded' : 'collapsed';

  CapabilityRow _folder(
    String id,
    String name, [
    Iterable<String> held = const [],
  ]) {
    final open = caps.isOpen(id, folder: true);
    final hidden = open ? const <String>[] : held;
    final mark = hidden.map(caps.seams.rowMark).nonNulls.firstOrNull;
    final changes = hidden
        .map(caps.seams.changeCount)
        .fold(0, (sum, count) => sum + count);
    return CapabilityRow(
      id: id,
      name: name,
      label: [
        '$name, folder, ${_state(open)}',
        ?mark?.toLowerCase(),
        ?_toReview(changes),
      ].join(', '),
      mark: mark,
      changes: changes,
      unfolds: true,
      folder: true,
      open: open,
    );
  }

  List<CapabilityRow> _grouped<T>(
    BridgeFolderKind kind,
    List<T> entries,
    String? Function(T entry) folderOf,
    List<CapabilityRow> Function(T entry, int depth, String? parent) rows,
    String Function(T entry) idOf,
  ) => [
    for (final (folder, held) in tree.grouped(kind, entries, folderOf)) ...[
      if (folder != null) _folder(folder.id, folder.name, held.map(idOf)),
      if (folder == null || caps.isOpen(folder.id, folder: true))
        for (final entry in held)
          ...rows(entry, folder == null ? 0 : 1, folder?.id),
    ],
  ];

  CapabilityRow _entry(
    BridgeCapabilityEntry entry,
    IconData icon,
    int depth,
    String? parent,
  ) {
    final name = entry.kind == BridgeCapabilityKind.mcpServer
        ? serverName(entry.name)
        : entry.name;
    return CapabilityRow(
      id: entry.id,
      name: name,
      label: _marked(entry.id, name),
      changes: caps.seams.changeCount(entry.id),
      icon: icon,
      depth: depth,
      parent: parent,
    );
  }

  List<CapabilityRow> _skill(
    BridgeSkillEntry skill,
    int depth,
    String? folder,
  ) {
    final open = caps.isOpen(skill.id);
    final name = skill.shown;
    return [
      CapabilityRow(
        id: skill.id,
        name: name,
        label: _marked(skill.id, '$name, skill, ${_state(open)}'),
        unfolds: true,
        open: open,
        depth: depth,
        parent: folder,
      ),
      if (open)
        for (final file in skill.files)
          CapabilityRow(
            id: file.id,
            name: file.name.split('/').last,
            label: _marked(file.id, '${file.name} in ${skill.name}'),
            changes: caps.seams.changeCount(file.id),
            depth: depth + 1,
            parent: skill.id,
            icon: file.kind == BridgeCapabilityKind.skillPage
                ? LucideIcons.fileText
                : null,
          ),
    ];
  }

  List<CapabilityRow> _liquidSkill(BridgeSkill skill) {
    final id = liquidId(skill.name);
    final open = caps.isOpen(id);
    return [
      CapabilityRow(
        id: id,
        name: skill.name,
        label: '${skill.name}, Liquid’s skill, read-only',
        unfolds: true,
        open: open,
        depth: 1,
        parent: liquidFolder,
      ),
      if (open)
        for (final file in skill.files)
          if (file.name != 'SKILL.md')
            CapabilityRow(
              id: liquidId(skill.name, file.name),
              name: file.name.split('/').last,
              label: '${file.name} in ${skill.name}, read-only',
              depth: 2,
              parent: id,
            ),
    ];
  }

  List<CapabilityRow> _cli(BridgeCliEntry cli, int depth, String? parent) {
    final note = cliNote(cli, _notes);
    return [
      CapabilityRow(
        id: cli.id,
        name: cli.name,
        label: [cli.name, 'CLI', ?note].join(', '),
        icon: LucideIcons.terminal,
        note: note,
        depth: depth,
        parent: parent,
      ),
    ];
  }

  List<CapabilityRow> _hostOnly(BridgeConfigKind kind, IconData? icon) => [
    for (final item in caps.seams.hostOnly())
      if (item.block.kind == kind)
        CapabilityRow(
          id: item.id,
          name: hostOnlyItem(item).title,
          label:
              '${_marked(item.id, hostOnlyItem(item).title)}, only on an '
              'agent host',
          icon: icon,
          pale: true,
        ),
  ];
}
