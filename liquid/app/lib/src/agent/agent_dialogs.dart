import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../workspace/page_icon.dart';
import '../session/agents_state.dart';
import 'key_pastes.dart';

Future<void> showRenameAgent(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final name = hosted.agent.title;
  final typed = await showOwnedDialog<String>(
    context: context,
    builder: (_) => _TextDialog(
      title: 'Rename agent',
      action: 'Rename',
      initial: name,
      hint: 'Up to 40 characters.',
    ),
  );
  final chosen = typed?.trim();
  if (chosen != null && chosen.isNotEmpty && chosen != name) {
    await agents.update(hosted, 'rename the agent', rename: chosen);
  }
}

Future<void> showAgentIcon(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final icon = await showOwnedDialog<String>(
    context: context,
    builder: (dialog) => Dialog(
      child: SizedBox(
        width: 340,
        height: 420,
        child: IconPicker(
          icon: hosted.agent.icon,
          onIcon: (icon) => Navigator.of(dialog).pop(icon),
        ),
      ),
    ),
  );
  if (icon != null && icon != hosted.agent.icon) {
    await agents.update(hosted, 'change the icon', icon: icon);
  }
}

void showEditInstructions(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) => unawaited(
  showOwnedDialog<void>(
    context: context,
    builder: (_) => _InstructionsDialog(agents: agents, hosted: hosted),
  ),
);

class _InstructionsDialog extends StatefulWidget {
  const _InstructionsDialog({required this.agents, required this.hosted});

  final AgentsState agents;
  final HostAgent hosted;

  @override
  State<_InstructionsDialog> createState() => _InstructionsDialogState();
}

class _InstructionsDialogState extends State<_InstructionsDialog> {
  late final _read = widget.agents.instructions(widget.hosted);

  @override
  Widget build(BuildContext context) => LoadedDialog(
    title: 'Instructions · ${widget.hosted.name}',
    load: _read,
    builder: (_, text) => switch (text) {
      final text? => _TextDialog(
        title: 'Instructions · ${widget.hosted.name}',
        action: 'Save',
        initial: text,
        hint: 'The first line, # name, is the agent’s name.',
        lines: 12,
        onSave: (saved) {
          if (saved != text) {
            unawaited(widget.agents.setInstructions(widget.hosted, saved));
          }
        },
      ),
      null => ActionDialog(
        title: 'Instructions · ${widget.hosted.name}',
        actions: const [],
        dismiss: 'Cancel',
        children: const [],
      ),
    },
  );
}

class _TextDialog extends StatefulWidget {
  const _TextDialog({
    required this.title,
    required this.action,
    required this.initial,
    required this.hint,
    this.lines = 1,
    this.onSave,
  });

  final String title;
  final String action;
  final String initial;
  final String hint;
  final int lines;
  final void Function(String text)? onSave;

  @override
  State<_TextDialog> createState() => _TextDialogState();
}

class _TextDialogState extends State<_TextDialog> {
  late final _text = TextEditingController(text: widget.initial);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _save() {
    widget.onSave?.call(_text.text);
    Navigator.of(context).pop(_text.text);
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.title,
    actions: [PrimaryButton(label: widget.action, onPressed: _save)],
    children: [
      WithoutKeys(
        builder: (keys) => TextField(
          key: const Key('agent-text'),
          controller: _text,
          autofocus: true,
          minLines: widget.lines,
          maxLines: widget.lines,
          decoration: const InputDecoration(isDense: true),
          inputFormatters: [keys],
          contextMenuBuilder: keys.menu,
        ),
      ),
      Text(widget.hint, style: DangerDialog.text(context)),
    ],
  );
}
