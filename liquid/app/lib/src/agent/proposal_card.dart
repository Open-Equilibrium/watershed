import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/lookup.dart';
import '../workspace/moved_rows.dart' show tellWork;
import '../workspace/template_parts.dart';
import 'agent_card_frame.dart';
import 'agent_cards.dart';
import 'proposed_changes.dart';
import 'value_loss.dart';

class const ProposalCard({
  super.key,
  required final AgentCards cards,
  required final ThreadKey thread,
  required final BridgeProposal proposal,
  required final String name,
}) extends StatefulWidget {
  @override
  State<ProposalCard> createState() => _ProposalCardState();
}

class _ProposalCardState() extends State<ProposalCard> {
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
    final BridgeProposal(title: chosen, :under, :joins) = proposal;
    return AgentCardFrame(
      title: preview == null
          ? '${widget.name} proposes a change'
          : 'Make ${chosen == null ? '' : '“${titled(chosen)}” from '}'
                '“${titled(preview.title)}”'
                '${under == null ? '' : ' under “${titled(under)}”'}'
                '${area == null ? '' : ' in ${titled(area.name)}'}?',
      actions: [
        SecondaryButton(
          label: 'Deny',
          onPressed: () => cards.denyProposal(widget.thread, proposal),
        ),
        PrimaryButton(label: 'Allow', onPressed: _allow),
      ],
      children: [
        if (preview == null) ...[
          Text(proposal.description),
          if (proposal.loss case final loss?)
            ValueLoss(loss)
          else if (proposal.sensitive == null && proposal.template == null)
            ProposedChanges(workspace: cards.workspace, proposal: proposal),
        ] else ...[
          Text('Proposed by ${widget.name}'),
          if (joins != null)
            Text('It becomes part of the template “${titled(joins)}”.'),
          TemplateParts(preview, proposed: true),
        ],
      ],
    );
  }

  Future<void> _allow() async {
    var asked = proposal;
    var changed = false;
    while (true) {
      if (!await _sure(asked, changed: changed) || !mounted) return;
      final settled = await cards.approve(
        widget.thread,
        asked,
        busy: (agents, work) {
          if (context.mounted) unawaited(tellWork(context, agents, work));
        },
      );
      if (settled) return;
      final now = await cards.proposalNow(asked.id);
      if (now == null || !mounted) return;
      asked = now;
      changed = true;
    }
  }

  Future<bool> _sure(BridgeProposal asked, {required bool changed}) async {
    final kind = asked.sensitive;
    final loss = asked.loss;
    if (loss == null && kind != .deletion && kind != .permission) return true;
    final allow = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: loss != null
            ? 'Allow this change of values?'
            : asked.moves
            ? 'Allow this move?'
            : kind == .deletion
            ? 'Allow this deletion?'
            : 'Allow this permission change?',
        action: 'Allow',
        children: [
          if (changed)
            Text(
              'The values have changed since you looked.',
              style: DangerDialog.text(context),
            ),
          Text(asked.description, style: DangerDialog.text(context)),
          if (loss != null) ValueLoss(loss),
        ],
      ),
    );
    return allow ?? false;
  }
}
