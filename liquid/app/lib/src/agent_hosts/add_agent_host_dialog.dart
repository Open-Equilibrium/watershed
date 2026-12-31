import 'package:flutter/material.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../theme/tokens.g.dart';
import 'agent_hosts.dart';

Future<SavedAgentHost?> askAgentHost(
  BuildContext context,
  AgentHostsController hosts,
) {
  final (address, code) = (TextEditingController(), TextEditingController());
  Widget field(
    FormDialogState form,
    String label,
    TextEditingController controller,
    String hint,
  ) => Column(
    crossAxisAlignment: .start,
    spacing: WsMetrics.space2,
    children: [
      ExcludeSemantics(
        child: Text(label, style: DangerDialog.text(form.context)),
      ),
      MergeSemantics(
        child: Semantics(
          label: label,
          child: TextField(
            controller: controller,
            autofocus: controller == address,
            enabled: !form.waiting,
            autocorrect: false,
            enableSuggestions: false,
            onSubmitted: controller == code ? (_) => form.submit() : null,
            decoration: InputDecoration(isDense: true, hintText: hint),
          ),
        ),
      ),
    ],
  );
  return askForm(
    context,
    FormDialog(
      title: 'Add agent host',
      action: 'Add agent host',
      doing: 'Adding…',
      wait: 'Wait until the agent host is added',
      fields: [address, code],
      wrong: () {
        final typed = address.text.trim();
        if (typed.isEmpty || code.text.trim().isEmpty) {
          return 'Enter the address and pairing code; nothing changed.';
        }
        final listed = hosts.value.hosts
            .where((host) => host.address == typed)
            .firstOrNull;
        return listed == null
            ? null
            : 'Could not add the agent host; nothing changed. ${listed.name} '
                  'is already listed.';
      },
      send: () => hosts.pair(address.text.trim(), code.text.trim()),
      failed: (error) => error is AgentHostsError ? error.message : '$error',
      children: (context, form) => [
        Text(
          'On the other host, run meta remote on, then meta invite --device. '
          'Enter the address and pairing code it shows.',
          style: DangerDialog.text(context),
        ),
        field(form, 'Host', address, 'ws://host:3774'),
        field(form, 'Pairing code', code, 'XXXX-XXXX'),
      ],
    ),
  );
}
