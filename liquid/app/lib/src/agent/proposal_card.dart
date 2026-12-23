import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/moved_rows.dart' show tellWork;
import 'agent_card_frame.dart';
import 'agent_cards.dart';

class const ProposalCard({
  super.key,
  required final AgentCards cards,
  required final ThreadKey thread,
  required final BridgeProposal proposal,
  required final String name,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AgentCardFrame(
    title: '$name proposes a change',
    actions: [
      SecondaryButton(
        label: 'Deny',
        onPressed: () => cards.denyProposal(thread, proposal),
      ),
      PrimaryButton(label: 'Allow', onPressed: () => _allow(context)),
    ],
    children: [Text(proposal.description)],
  );

  Future<void> _allow(BuildContext context) async {
    final kind = proposal.sensitive;
    if (kind == .deletion || kind == .permission) {
      final allow = await showOwnedDialog<bool>(
        context: context,
        builder: (context) => DangerDialog(
          title: kind == .deletion
              ? 'Allow this deletion?'
              : 'Allow this permission change?',
          action: 'Allow',
          children: [
            Text(proposal.description, style: DangerDialog.text(context)),
          ],
        ),
      );
      if (allow != true || !context.mounted) return;
    }
    await cards.approve(
      thread,
      proposal,
      busy: (agents, work) {
        if (context.mounted) unawaited(tellWork(context, agents, work));
      },
    );
  }
}
