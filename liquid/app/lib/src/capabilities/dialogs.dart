import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/capabilities_area.dart';
import '../theme/tokens.g.dart';
import 'area_state.dart';
import 'dialog_form.dart';
import 'how_used.dart';
import 'sync_report.dart';

final _skillName = RegExp(r'^[a-z0-9-]{1,64}$');

const _skillRule = 'Lowercase letters, numbers and hyphens';

final _serverName = RegExp(r'^[a-z][a-z0-9_-]{0,47}$');
const _serverRule =
    'Up to 48 lowercase letters, numbers, - or _, starting with a letter';

String? _skillProblem(CapabilitiesState caps, String typed, [String? except]) =>
    _skillName.hasMatch(typed)
    ? takenName(typed, [
        for (final skill in caps.tree.value?.skills ?? <BridgeSkillEntry>[])
          if (skill.id != except) skill.name,
      ], 'skill')
    : _skillRule;

String? _serverProblem(
  CapabilitiesState caps,
  String typed, [
  String? except,
]) => _serverName.hasMatch(typed)
    ? takenName(typed, [
        for (final server
            in caps.tree.value?.mcpServers ?? <BridgeCapabilityEntry>[])
          if (server.id != except) serverName(server.name),
      ], 'MCP server')
    : _serverRule;

const _startsOff = 'Starts off in every set.';

String oneLine(String text) => text.trim().replaceAll(RegExp(r'\s+'), ' ');

Future<void> newSkillAsked(BuildContext context, CapabilitiesState caps) async {
  final name = TextEditingController();
  final description = TextEditingController();
  var byName = false;
  final created = await showDialog<(String, String)>(
    context: context,
    builder: (_) => DialogForm(
      fields: [name, description],
      build: (context, changed) {
        final typed = name.text;
        final wrong = _skillProblem(caps, typed);
        final fine = wrong == null;
        final said = oneLine(description.text);
        return ActionDialog(
          title: 'New skill',
          actions: [
            PrimaryButton(
              label: 'Create skill',
              onPressed: fine && said.isNotEmpty
                  ? () =>
                        Navigator.of(context)
                            .pop((name.text, oneLine(description.text)))
                  : null,
              disabledReason: fine
                  ? 'Say what the skill does and when to use it'
                  : wrong,
            ),
          ],
          children: [
            DialogField(
              label: 'Name',
              controller: name,
              autofocus: true,
              prefix: byName ? '/' : null,
              problem: typed.isNotEmpty && !fine,
              hint: wrong ?? _skillRule,
            ),
            DialogField(
              label: 'Description',
              controller: description,
              lines: 3,
              placeholder:
                  'What it does and when to use it. Agents read this to '
                  'decide.',
            ),
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: WsMetrics.space2,
              children: [
                const DialogLabel('How it’s used'),
                HowUsed(
                  name: fine ? typed : '',
                  byName: byName,
                  onChanged: (value) {
                    byName = value;
                    changed();
                  },
                ),
              ],
            ),
            Text(_startsOff, style: DangerDialog.text(context)),
          ],
        );
      },
    ),
  );
  if (created case (final name, final description)) {
    await caps.newSkill(name, description, byName: byName);
  }
}

Future<void> newMcpServerAsked(
  BuildContext context,
  CapabilitiesState caps,
) async {
  final name = TextEditingController();
  var url = false;
  final created = await showDialog<String>(
    context: context,
    builder: (_) => DialogForm(
      fields: [name],
      build: (context, changed) {
        final typed = name.text.trim();
        final problem = typed.isEmpty ? null : _serverProblem(caps, typed);
        return ActionDialog(
          title: 'New MCP server',
          actions: [
            PrimaryButton(
              label: 'Create MCP server',
              onPressed: typed.isEmpty || problem != null
                  ? null
                  : () => Navigator.of(context).pop(name.text.trim()),
              disabledReason: problem ?? 'Name the MCP server',
            ),
          ],
          children: [
            DialogField(
              label: 'Name',
              controller: name,
              autofocus: true,
              hint: problem ?? _serverRule,
              problem: problem != null,
            ),
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space2,
              children: [
                const DialogLabel('Connects by'),
                Segments<bool>(
                  options: const [(false, 'Command'), (true, 'URL')],
                  selected: url,
                  onSelect: (value) {
                    url = value;
                    changed();
                  },
                ),
                Text(
                  url
                      ? 'Connects to a server at an address over HTTP.'
                      : 'Starts a program on each agent host and talks to it '
                            'over stdio.',
                  style: DangerDialog.text(context),
                ),
              ],
            ),
            Text(_startsOff, style: DangerDialog.text(context)),
          ],
        );
      },
    ),
  );
  if (created != null) await caps.newMcpServer(created, url: url);
}

Future<void> addFileAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeSkillEntry skill,
) async {
  final path = await nameAsked(
    context,
    title: 'Add a file to ${skill.name}',
    action: 'Add file',
    label: 'Path in the skill',
    hint:
        'A Markdown file opens as a Page; any other file opens as a Code '
        'Block that the agent hosts check.',
  );
  if (path != null) await caps.addFile(skill.id, path);
}

Future<void> renameAsked(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) async {
  final file =
      item.kind == BridgeCapabilityKind.skillCode ||
      item.kind == BridgeCapabilityKind.skillPage;
  final before = item.kind == BridgeCapabilityKind.mcpServer
      ? serverName(item.name)
      : item.name;
  final (rule, problem) = switch (item.kind) {
    BridgeCapabilityKind.skill => (
      _skillRule,
      (String typed) => _skillProblem(caps, typed, item.id),
    ),
    BridgeCapabilityKind.mcpServer => (
      _serverRule,
      (String typed) => _serverProblem(caps, typed, item.id),
    ),
    _ => (null, null),
  };
  final name = await nameAsked(
    context,
    title: 'Rename “$before”',
    action: 'Rename',
    label: file ? 'Path in the skill' : 'Name',
    before: before,
    hint: rule,
    problem: problem == null
        ? null
        : (typed) => typed.isEmpty ? null : problem(typed),
  );
  if (name != null) await caps.renameAsked(item.id, name);
}

Future<void> deleteAsked(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) async {
  final hosts = caps.seams.hosts();
  final on = hosts.isEmpty ? 'every agent host' : listed(hosts);
  final skill = item.skill?.name ?? '';
  final sets = [
    if (caps.tree.value case final tree?)
      for (final set in tree.setsWith(item.id)) set.name,
  ];
  final (title, line) = switch (item.kind) {
    BridgeCapabilityKind.instruction => (
      'Delete the instruction “${item.name}”?',
      'It leaves CLAUDE.md and AGENTS.md on $on.',
    ),
    BridgeCapabilityKind.skill => (
      'Delete the skill “${item.name}”?',
      'It and its files leave $on.',
    ),
    BridgeCapabilityKind.mcpServer => (
      'Delete the MCP server “${item.title}”?',
      'It leaves $on.',
    ),
    _ => ('Delete “${item.name}” from $skill?', 'It leaves $skill on $on.'),
  };
  final confirmed = await deletionConfirmed(
    context,
    title: title,
    lines: [
      if (sets.isNotEmpty)
        sets.length == 1
            ? 'The set ${sets.single} loses it.'
            : 'The sets ${listed(sets)} lose it.',
      line,
    ],
  );
  if (confirmed) await caps.delete(item.id);
}
