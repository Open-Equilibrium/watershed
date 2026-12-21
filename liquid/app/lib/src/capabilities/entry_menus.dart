import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_state.dart';
import 'catalog_changes.dart';
import 'catalog_dialogs.dart';
import 'dialogs.dart';
import 'glyphs.dart';
import 'tide_skill.dart';

typedef Choose = ValueChanged<VoidCallback>;
typedef EntryMenu = List<MenuEntry> Function(Choose choose);

MenuRow _row(
  Choose choose,
  IconData? icon,
  String label,
  VoidCallback run, {
  bool danger = false,
  bool checked = false,
}) => MenuRow(
  icon: icon,
  label: label,
  danger: danger,
  checked: checked,
  onTap: () => choose(run),
);

BridgeFolderKind? folderKindOf(CapabilityItem item) => switch (item.kind) {
  _ when !item.inSets => null,
  BridgeCapabilityKind.skill => BridgeFolderKind.skill,
  _ => BridgeFolderKind.mcpServer,
};

MenuRow _moveToFolder(
  BuildContext context,
  CapabilitiesState caps,
  Choose choose,
  String item,
  BridgeFolderKind kind,
  String? held,
) {
  final folders = caps.tree.value?.foldersOf(kind) ?? const [];
  void move(String? folder) => unawaited(caps.moveToFolder(item, kind, folder));
  return MenuRow.submenu(
    icon: LucideIcons.folder,
    label: 'Move to folder',
    submenu: [
      for (final folder in folders)
        _row(
          choose,
          null,
          folder.name,
          () => move(folder.id),
          checked: folder.id == held,
        ),
      if (held != null) _row(choose, null, 'No folder', () => move(null)),
      if (folders.isNotEmpty) const MenuDivider(),
      _row(
        choose,
        null,
        'New folder…',
        () => unawaited(newFolderAsked(context, caps, kind, holding: item)),
      ),
    ],
  );
}

EntryMenu? itemMenu(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) {
  if (!item.ours) return null;
  final noun = switch (item.kind) {
    BridgeCapabilityKind.instruction => 'instruction',
    BridgeCapabilityKind.skill => 'skill',
    BridgeCapabilityKind.mcpServer => 'MCP server',
    _ => 'file',
  };
  void history() => caps.workspace.history.value = item.page
      ? (block: null, name: item.name, page: item.id)
      : (block: item.id, name: item.name, page: null);
  final kind = folderKindOf(item);
  return (choose) => [
    if (item.skill case final skill?
        when item.kind == BridgeCapabilityKind.skill)
      _row(
        choose,
        LucideIcons.plus,
        'Add file…',
        () => unawaited(addFileAsked(context, caps, skill)),
      ),
    if (item.kind != BridgeCapabilityKind.instruction)
      _row(
        choose,
        LucideIcons.pencil,
        'Rename…',
        () => unawaited(renameAsked(context, caps, item)),
      ),
    if (kind != null)
      _moveToFolder(
        context,
        caps,
        choose,
        item.id,
        kind,
        caps.tree.value?.folderOf(item.id),
      ),
    if (item.kind == BridgeCapabilityKind.mcpServer)
      if (caps.asJson.value == item.id)
        _row(
          choose,
          LucideIcons.list,
          'Edit as form',
          () => caps.asJson.value = null,
        )
      else
        _row(
          choose,
          LucideIcons.code,
          'Edit as JSON',
          () => caps.asJson.value = item.id,
        ),
    _row(choose, LucideIcons.clock, 'History', history),
    const MenuDivider(),
    _row(
      choose,
      LucideIcons.trash,
      'Delete $noun…',
      () => unawaited(deleteAsked(context, caps, item)),
      danger: true,
    ),
  ];
}

EntryMenu setMenu(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilitySet set,
  List<HostAgent> agents,
) =>
    (choose) => [
      _row(
        choose,
        LucideIcons.pencil,
        'Rename…',
        () => unawaited(renameSetAsked(context, caps, set)),
      ),
      if (caps.tree.value?.defaultSet == set.id)
        _row(
          choose,
          LucideIcons.circleSlash,
          'Use No set for new threads',
          () => unawaited(caps.setDefaultSet(null)),
        )
      else
        _row(
          choose,
          LucideIcons.check,
          'Make default for new threads',
          () => unawaited(caps.setDefaultSet(set)),
        ),
      const MenuDivider(),
      _row(
        choose,
        LucideIcons.trash,
        'Delete capability set…',
        () => unawaited(deleteSetAsked(context, caps, set, agents)),
        danger: true,
      ),
    ];

bool canMakeSkill(CapabilitiesState caps, BridgeCliEntry cli) =>
    cli.id != liqId &&
    caps.workspace.askTide != null &&
    (caps.notes.value.naming(cli)?.isEmpty ?? false);

EntryMenu? cliMenu(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCliEntry cli,
) {
  void copy() => unawaited(Clipboard.setData(ClipboardData(text: cli.name)));
  if (cli.id == liqId) return null;
  final ws = context.ws;
  return (choose) => [
    if (canMakeSkill(caps, cli))
      MenuRow.custom(
        leading: Icon(
          LucideIcons.sparkles,
          size: WsMetrics.iconMd,
          color: ws.tide,
        ),
        onTap: () => choose(() => unawaited(makeSkillWithTide(caps, cli))),
        child: Text.rich(
          TextSpan(
            text: 'Make a skill with ',
            children: [
              TextSpan(
                text: 'Tide',
                style: TextStyle(
                  color: ws.tide,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
            ],
          ),
          style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
        ),
      ),
    _row(choose, LucideIcons.copy, 'Copy name', copy),
    _row(
      choose,
      LucideIcons.pencil,
      'Edit…',
      () => unawaited(cliAsked(context, caps, cli)),
    ),
    _moveToFolder(
      context,
      caps,
      choose,
      cli.id,
      BridgeFolderKind.cli,
      cli.folder,
    ),
    const MenuDivider(),
    _row(
      choose,
      LucideIcons.trash,
      'Delete CLI…',
      () => unawaited(deleteCliAsked(context, caps, cli)),
      danger: true,
    ),
  ];
}

EntryMenu folderMenu(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilityFolder folder,
) =>
    (choose) => [
      _row(
        choose,
        LucideIcons.pencil,
        'Rename…',
        () => unawaited(renameFolderAsked(context, caps, folder)),
      ),
      const MenuDivider(),
      _row(
        choose,
        LucideIcons.trash,
        'Delete folder…',
        () => unawaited(deleteFolderAsked(context, caps, folder)),
        danger: true,
      ),
    ];

List<MenuEntry> newSkillMenu(
  BuildContext context,
  CapabilitiesState caps,
  Choose choose,
) => [
  _row(
    choose,
    CapabilityGlyphs.skill,
    'New skill…',
    () => unawaited(newSkillAsked(context, caps)),
  ),
  _row(
    choose,
    LucideIcons.folder,
    'New folder…',
    () => unawaited(newFolderAsked(context, caps, BridgeFolderKind.skill)),
  ),
];

List<MenuEntry> newEntryMenu(
  BuildContext context,
  CapabilitiesState caps,
  Choose choose,
) => [
  _row(
    choose,
    CapabilityGlyphs.set,
    'New capability set…',
    () => unawaited(newSetAsked(context, caps)),
  ),
  _row(
    choose,
    LucideIcons.fileText,
    'New instruction',
    () => unawaited(caps.newInstruction()),
  ),
  _row(
    choose,
    CapabilityGlyphs.skill,
    'New skill…',
    () => unawaited(newSkillAsked(context, caps)),
  ),
  _row(
    choose,
    CapabilityGlyphs.server,
    'New MCP server…',
    () => unawaited(newMcpServerAsked(context, caps)),
  ),
  _row(
    choose,
    LucideIcons.terminal,
    'Add CLI or script…',
    () => unawaited(cliAsked(context, caps)),
  ),
];
