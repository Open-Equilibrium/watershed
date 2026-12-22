import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/role.dart';
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/lookup.dart';
import '../workspace/template_parts.dart';
import 'agent_card_frame.dart';
import 'agent_cards.dart';

class ProposalCard extends StatefulWidget {
  const ProposalCard({
    super.key,
    required this.cards,
    required this.thread,
    required this.proposal,
    required this.name,
  });

  final AgentCards cards;
  final ThreadKey thread;
  final BridgeProposal proposal;
  final String name;

  @override
  State<ProposalCard> createState() => _ProposalCardState();
}

class _ProposalCardState extends State<ProposalCard> {
  BridgeTemplatePreview? _preview;

  AgentCards get cards => widget.cards;
  BridgeProposal get proposal => widget.proposal;

  @override
  void initState() {
    super.initState();
    if (proposal.template case final template?) unawaited(_read(template));
  }

  Future<void> _read(String template) async {
    final workspace = cards.workspace;
    try {
      final read = await workspace.workspace.templatePreview(
        template: template,
      );
      if (mounted) setState(() => _preview = read);
    } on Object catch (error) {
      workspace.readFailed(error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final area = cards.workspace.areas.value.byId(proposal.area);
    return AgentCardFrame(
      title: preview == null
          ? '${widget.name} proposes a change'
          : 'Make “${titled(preview.title)}”'
                '${area == null ? '' : ' in ${titled(area.name)}'}?',
      actions: [
        SecondaryButton(
          label: 'Deny',
          onPressed: () => cards.denyProposal(widget.thread, proposal),
        ),
        PrimaryButton(label: 'Allow', onPressed: _allow),
      ],
      children: [
        if (preview == null)
          Text(proposal.description)
        else ...[
          Text('Proposed by ${widget.name}'),
          TemplateParts(preview, proposed: true),
        ],
      ],
    );
  }

  Future<void> _allow() async {
    final kind = proposal.sensitive;
    if (kind == BridgeSensitive.deletion ||
        kind == BridgeSensitive.permission) {
      final allow = await showOwnedDialog<bool>(
        context: context,
        builder: (context) => DangerDialog(
          title: kind == BridgeSensitive.deletion
              ? 'Allow this deletion?'
              : 'Allow this permission change?',
          action: 'Allow',
          children: [
            Text(proposal.description, style: DangerDialog.text(context)),
          ],
        ),
      );
      if (allow != true || !mounted) return;
    }
    await cards.approve(widget.thread, proposal);
  }
}
