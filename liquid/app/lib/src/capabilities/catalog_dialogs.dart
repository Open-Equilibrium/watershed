import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show plural;
import '../rust/api/capability_sets.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart' show HostAgent;
import 'area_state.dart';
import 'catalog_changes.dart';
import '../dialog_form.dart';
import 'dialogs.dart';
import 'sync_report.dart' show listed;

List<HostAgent> agentsWith(BridgeCapabilitySet set, List<HostAgent> agents) => [
  for (final agent in agents)
    if (agent.agent.setId == set.id) agent,
];

String? Function(String) _setTaken(CapabilitiesState caps, [String? except]) =>
    (typed) => takenName(typed, [
      for (final set in caps.tree.value?.sets ?? <BridgeCapabilitySet>[])
        if (set.id != except) set.name,
    ], 'capability set');

Future<void> newSetAsked(BuildContext context, CapabilitiesState caps) async {
  final name = await nameAsked(
    context,
    title: 'New capability set',
    action: 'Create set',
    hint: 'Skills and MCP servers start off in it.',
    problem: _setTaken(caps),
  );
  if (name != null) await caps.newSet(name);
}

Future<void> renameSetAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilitySet set,
) async {
  final name = await nameAsked(
    context,
    title: 'Rename “${set.name}”',
    action: 'Rename',
    before: set.name,
    problem: _setTaken(caps, set.id),
  );
  if (name != null) await caps.renameSet(set, name);
}

Future<void> deleteSetAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilitySet set,
  List<HostAgent> agents,
) async {
  final names = {for (final agent in agentsWith(set, agents)) agent.title};
  final threads = await caps.seams.threadsWith(set.id);
  if (!context.mounted) return;
  final affected = [
    ...names,
    if (threads == null)
      names.isEmpty ? 'Threads that use it' : 'the threads that use it'
    else if (threads > 0)
      plural(threads, 'thread'),
  ];
  final one = names.length + (threads ?? 2) == 1;
  final confirmed = await deletionConfirmed(
    context,
    title: 'Delete the capability set “${set.name}”?',
    lines: [
      if (affected.isEmpty)
        'No thread on a connected agent host uses it.'
      else
        '${listed(affected)} ${one ? 'continues' : 'continue'} with No set.',
      if (caps.tree.value?.defaultSet == set.id)
        'New threads without an agent start with No set.',
    ],
  );
  if (confirmed) await caps.deleteSet(set);
}

Future<void> cliAsked(
  BuildContext context,
  CapabilitiesState caps, [
  BridgeCliEntry? cli,
]) async {
  final name = TextEditingController(text: cli?.name);
  final command = TextEditingController(text: cli?.command);
  final description = TextEditingController(text: cli?.description);
  final others = [
    liqCli.name,
    for (final other in caps.tree.value?.clis ?? <BridgeCliEntry>[])
      if (other.id != cli?.id) other.name,
  ];
  final given = await showDialog<(String, String, String)>(
    context: context,
    builder: (_) => DialogForm(
      fields: [name, command, description],
      build: (context, _) {
        final typed = name.text.trim();
        final run = command.text.trim();
        final taken = takenName(typed, others, 'CLI');
        return ActionDialog(
          title: cli == null ? 'Add CLI or script' : 'Edit “${cli.name}”',
          actions: [
            PrimaryButton(
              label: cli == null ? 'Add' : 'Save',
              onPressed: typed.isEmpty || run.isEmpty || taken != null
                  ? null
                  : () => Navigator.of(context).pop((
                      name.text.trim(),
                      command.text.trim(),
                      oneLine(description.text),
                    )),
              disabledReason: taken ?? 'Give its name and its command',
            ),
          ],
          children: [
            DialogField(
              label: 'Name',
              controller: name,
              autofocus: true,
              hint: taken ?? 'Skills that name it show beside it',
              problem: taken != null,
            ),
            DialogField(
              label: 'Command',
              controller: command,
              code: true,
              hint: 'As an agent types it on the agent hosts',
            ),
            DialogField(
              label: 'Description',
              controller: description,
              placeholder: 'What it’s for',
            ),
          ],
        );
      },
    ),
  );
  if (given case (final name, final command, final description)) {
    await (cli == null
        ? caps.newCli(name, command, description)
        : caps.editCli(cli, name, command, description));
  }
}

Future<void> deleteCliAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCliEntry cli,
) async {
  final skills = caps.notes.value.naming(cli) ?? const [];
  final confirmed = await deletionConfirmed(
    context,
    title: 'Delete the CLI “${cli.name}”?',
    lines: [
      [
        'It leaves this list, not the agent hosts.',
        if (skills.isNotEmpty)
          '${listed(skills)} still ${skills.length == 1 ? 'names' : 'name'} '
              'it.',
      ].join(' '),
    ],
  );
  if (confirmed) await caps.deleteCli(cli);
}

String? Function(String) _folderTaken(
  CapabilitiesState caps,
  FolderKind kind, [
  String? except,
]) =>
    (typed) => takenName(typed, [
      if (kind == .skill) liquidDefaults,
      if (caps.tree.value case final tree?)
        for (final folder in tree.foldersOf(kind))
          if (folder.id != except) folder.name,
    ], 'folder');

Future<void> newFolderAsked(
  BuildContext context,
  CapabilitiesState caps,
  FolderKind kind, {
  String? holding,
}) async {
  final name = await nameAsked(
    context,
    title: 'New folder',
    action: 'Create folder',
    problem: _folderTaken(caps, kind),
  );
  if (name == null) return;
  final folder = await caps.newFolder(kind, name);
  if (folder != null && holding != null) {
    await caps.moveToFolder(holding, kind, folder);
  }
}

Future<void> renameFolderAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilityFolder folder,
) async {
  final name = await nameAsked(
    context,
    title: 'Rename “${folder.name}”',
    action: 'Rename',
    before: folder.name,
    problem: _folderTaken(caps, folder.kind, folder.id),
  );
  if (name != null) await caps.renameFolder(folder, name);
}

Future<void> deleteFolderAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeCapabilityFolder folder,
) async {
  final confirmed = await deletionConfirmed(
    context,
    title: 'Delete the folder “${folder.name}”?',
    lines: const ['Its entries stay, outside the folder.'],
  );
  if (confirmed) await caps.deleteFolder(folder);
}
