import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import 'agent_card_frame.dart';
import 'agent_cards.dart';

class ProposalCard extends StatelessWidget {
  const ProposalCard({
    super.key,
    required this.cards,
    required this.thread,
    required this.proposal,
    required this.name,
  });

  final AgentCards cards;
  final String thread;
  final BridgeProposal proposal;
  final String name;

  @override
  Widget build(BuildContext context) => AgentCardFrame(
    title: '$name proposes a change',
    actions: [
      SecondaryButton(
        label: 'Deny',
        onPressed: () => cards.denyProposal(thread, proposal),
      ),
      PrimaryButton(
        label: 'Allow',
        onPressed: () => cards.approve(thread, proposal),
      ),
    ],
    children: [Text(proposal.description)],
  );
}
