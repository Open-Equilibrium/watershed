import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../owned_subtree.dart';
import '../session/agents_state.dart';
import '../workspace/page_icon.dart';

Future<void> showRenameAgent(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final name = await askText(
    context,
    title: 'Rename agent',
    action: 'Rename',
    before: hosted.agent.title,
    hint: 'Up to 40 characters.',
  );
  if (name != null) {
    await agents.update(hosted, 'rename the agent', rename: name);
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

Future<void> showEditInstructions(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final title = 'Instructions · ${hosted.name}';
  final read = agents.instructions(hosted);
  final text = await showOwnedDialog<String>(
    context: context,
    builder: (_) => LoadedDialog(
      title: title,
      load: read,
      builder: (_, text) => text == null
          ? ActionDialog(
              title: title,
              actions: const [],
              dismiss: 'Cancel',
              children: const [],
            )
          : TextDialog(
              title: title,
              action: 'Save',
              label: 'Instructions',
              before: text,
              hint: 'The first line, # name, is the agent’s name.',
              lines: 12,
            ),
    ),
  );
  if (text != null) await agents.setInstructions(hosted, text);
}
