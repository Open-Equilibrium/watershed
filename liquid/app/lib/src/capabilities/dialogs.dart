import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/capabilities_area.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_state.dart';

final _skillName = RegExp(r'^[a-z0-9-]{1,64}$');

class _Field extends StatelessWidget {
  const _Field({
    required this.label,
    required this.controller,
    this.hint,
    this.problem = false,
    this.placeholder,
    this.suffix,
    this.lines = 1,
    this.autofocus = false,
  });

  final String label;
  final TextEditingController controller;
  final String? hint;
  final bool problem;
  final String? placeholder;
  final String? suffix;
  final int lines;
  final bool autofocus;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        Text(
          label,
          style: TextStyle(
            fontSize: WsMetrics.fsCompact,
            fontWeight: WsMetrics.fwMedium,
            color: ws.text,
          ),
        ),
        TextField(
          key: Key('$label field'),
          controller: controller,
          autofocus: autofocus,
          minLines: lines,
          maxLines: lines,
          decoration: InputDecoration(
            isDense: true,
            hintText: placeholder,
            suffixText: suffix,
          ),
        ),
        if (hint case final hint?)
          Text(
            hint,
            style: DangerDialog.text(context)
                .copyWith(color: problem ? ws.danger : null),
          ),
      ],
    );
  }
}

class _Form extends StatefulWidget {
  const _Form({required this.fields, required this.build});

  final List<TextEditingController> fields;
  final Widget Function(BuildContext context, VoidCallback changed) build;

  @override
  State<_Form> createState() => _FormState();
}

class _FormState extends State<_Form> {
  late final _fields = Listenable.merge(widget.fields);

  @override
  void initState() {
    super.initState();
    _fields.addListener(_changed);
  }

  @override
  void dispose() {
    _fields.removeListener(_changed);
    for (final field in widget.fields) {
      field.dispose();
    }
    super.dispose();
  }

  void _changed() => setState(() {});

  @override
  Widget build(BuildContext context) => widget.build(context, _changed);
}

Future<void> newSkillAsked(BuildContext context, CapabilitiesState caps) async {
  final name = TextEditingController();
  final description = TextEditingController();
  final created = await showDialog<bool>(
    context: context,
    builder: (_) => _Form(
      fields: [name, description],
      build: (context, changed) {
        final typed = name.text;
        final fine = _skillName.hasMatch(typed);
        final ready = fine && description.text.trim().isNotEmpty;
        return ActionDialog(
          title: 'New skill',
          cancelled: false,
          actions: [
            PrimaryButton(
              label: 'Create skill',
              onPressed: ready ? () => Navigator.of(context).pop(true) : null,
              disabledReason: fine
                  ? 'Say what the skill does and when to use it'
                  : 'Name it with lowercase letters, numbers and hyphens',
            ),
          ],
          children: [
            _Field(
              label: 'Name',
              controller: name,
              autofocus: true,
              problem: typed.isNotEmpty && !fine,
              hint:
                  'Lowercase letters, numbers and hyphens, as Claude Code '
                  'and Codex name skills.',
            ),
            _Field(
              label: 'Description',
              controller: description,
              lines: 3,
              placeholder:
                  'What it does and when to use it. Agents read this to '
                  'decide.',
            ),
          ],
        );
      },
    ),
  );
  if (created == true) {
    await caps.newSkill(name.text, description.text.trim());
  }
}

Future<void> newMcpServerAsked(
  BuildContext context,
  CapabilitiesState caps,
) async {
  final name = TextEditingController();
  var url = false;
  final created = await showDialog<bool>(
    context: context,
    builder: (_) => _Form(
      fields: [name],
      build: (context, changed) {
        final ready = name.text.trim().isNotEmpty;
        return ActionDialog(
          title: 'New MCP server',
          cancelled: false,
          actions: [
            PrimaryButton(
              label: 'Create MCP server',
              onPressed: ready ? () => Navigator.of(context).pop(true) : null,
              disabledReason: 'Name the MCP server',
            ),
          ],
          children: [
            _Field(
              label: 'Name',
              controller: name,
              autofocus: true,
              suffix: '.json',
            ),
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space2,
              children: [
                Text(
                  'Connects by',
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwMedium,
                    color: context.ws.text,
                  ),
                ),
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
          ],
        );
      },
    ),
  );
  if (created == true) await caps.newMcpServer(name.text.trim(), url: url);
}

Future<void> addFileAsked(
  BuildContext context,
  CapabilitiesState caps,
  BridgeSkillEntry skill,
) async {
  final path = TextEditingController();
  final added = await showDialog<bool>(
    context: context,
    builder: (_) => _Form(
      fields: [path],
      build: (context, changed) {
        return ActionDialog(
          title: 'Add a file to ${skill.name}',
          cancelled: false,
          actions: [
            PrimaryButton(
              label: 'Add file',
              onPressed: path.text.trim().isEmpty
                  ? null
                  : () => Navigator.of(context).pop(true),
              disabledReason: 'Give the file’s path in the skill',
            ),
          ],
          children: [
            _Field(
              label: 'Path in the skill',
              controller: path,
              autofocus: true,
              hint:
                  'A Markdown file opens as a Page; any other file opens as '
                  'a Code Block that the agent hosts check.',
            ),
          ],
        );
      },
    ),
  );
  if (added == true) await caps.addFile(skill.id, path.text.trim());
}

String _bare(CapabilityItem item) =>
    item.kind == BridgeCapabilityKind.mcpServer && item.name.endsWith('.json')
    ? item.name.substring(0, item.name.length - '.json'.length)
    : item.name;

Future<void> renameAsked(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) async {
  final file =
      item.kind == BridgeCapabilityKind.skillCode ||
      item.kind == BridgeCapabilityKind.skillPage;
  final name = TextEditingController(
    text: _bare(item),
  )..selection = TextSelection(baseOffset: 0, extentOffset: _bare(item).length);
  final renamed = await showDialog<bool>(
    context: context,
    builder: (_) => _Form(
      fields: [name],
      build: (context, changed) {
        return ActionDialog(
          title: 'Rename “${item.name}”',
          cancelled: false,
          actions: [
            PrimaryButton(
              label: 'Rename',
              onPressed: name.text.trim().isEmpty
                  ? null
                  : () => Navigator.of(context).pop(true),
              disabledReason: 'Give it a name',
            ),
          ],
          children: [
            _Field(
              label: file ? 'Path in the skill' : 'Name',
              controller: name,
              autofocus: true,
              suffix: item.kind == BridgeCapabilityKind.mcpServer
                  ? '.json'
                  : null,
            ),
          ],
        );
      },
    ),
  );
  if (renamed == true && name.text.trim() != _bare(item)) {
    await caps.renameAsked(item.id, name.text.trim());
  }
}

String _hosts(List<String> hosts) => switch (hosts) {
  [] => 'every agent host',
  [final one] => one,
  [...final rest, final last] => '${rest.join(', ')} and $last',
};

Future<void> deleteAsked(
  BuildContext context,
  CapabilitiesState caps,
  CapabilityItem item,
) async {
  final on = _hosts(caps.seams.hosts());
  final skill = item.skill?.name ?? '';
  final (title, body, action) = switch (item.kind) {
    BridgeCapabilityKind.instruction => (
      'Delete the instruction “${item.name}”?',
      'It leaves CLAUDE.md and AGENTS.md on $on.',
      'Delete instruction',
    ),
    BridgeCapabilityKind.skill => (
      'Delete the skill “${item.name}”?',
      'It and its files leave $on.',
      'Delete skill',
    ),
    BridgeCapabilityKind.mcpServer => (
      'Delete the MCP server “${item.name}”?',
      'It leaves Claude Code and Codex on $on.',
      'Delete MCP server',
    ),
    _ => (
      'Delete “${item.name}” from $skill?',
      'It leaves $skill on $on.',
      'Delete file',
    ),
  };
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => DangerDialog(
      title: title,
      action: action,
      children: [
        Text(
          '$body History brings it back.',
          style: DangerDialog.text(context),
        ),
      ],
    ),
  );
  if (confirmed == true) unawaited(caps.delete(item.id));
}
