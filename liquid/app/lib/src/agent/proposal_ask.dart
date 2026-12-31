import 'dart:async';

import 'package:flutter/material.dart';

import '../confirm.dart';
import '../format.dart';
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../workspace/lookup.dart';
import '../workspace/moved_rows.dart' show tellWork;
import '../workspace/template_parts.dart';
import 'agent_ask.dart';
import 'agent_cards.dart';
import 'proposed_changes.dart';
import 'value_loss.dart';

class ProposalAsk(final AgentCards cards, final BridgeProposal proposal)
    extends StatefulWidget
    with AskCard {
  this : super(key: ValueKey('proposal ${proposal.id}'));

  @override
  AskHead get head => cards.headOf(
    'proposal ${proposal.id}',
    LucideIcons.filePen,
    'Proposed change',
    proposal.host,
    proposal.thread,
    proposal.at,
  );

  @override
  String get news => 'proposes a change';

  @override
  State<ProposalAsk> createState() => _ProposalAskState();
}

class _ProposalAskState() extends State<ProposalAsk> {
  BridgeTemplatePreview? _preview;
  int _count = 0;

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

  String _makes(BridgeTemplatePreview preview) {
    final area = cards.workspace.areas.value.byId(proposal.area);
    final BridgeProposal(title: chosen, :under) = proposal;
    return 'Make ${chosen == null ? '' : '“${titled(chosen)}” from '}'
        '“${titled(preview.title)}”'
        '${under == null ? '' : ' under “${titled(under)}”'}'
        '${area == null ? '' : ' in ${titled(area.name)}'}?';
  }

  String get _then {
    final loss = proposal.loss;
    if (loss == null) {
      return '${_count > 1 ? 'Allow applies all ${grouped(_count)} changes at '
                    'once. ' : 'Allow applies this at once. '}'
          'History keeps the old values.';
    }
    final count = loss.fields.fold(0, (sum, field) => sum + field.rows.toInt());
    return count == 0
        ? 'History keeps the old values.'
        : '${counted(count, 'value')} ${count == 1 ? 'changes' : 'change'}. '
              'History keeps the old values.';
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final joins = proposal.joins;
    final loss = proposal.loss;
    final asksAgain = _asksAgain(proposal);
    return AgentAskCard(
      widget.head,
      AgentAsk(
        box: [
          if (preview != null) ...[
            Text(_makes(preview)),
            if (joins != null)
              Text('It becomes part of the template “${titled(joins)}”.'),
            TemplateParts(preview),
          ] else ...[
            Text(proposal.description),
            if (loss != null)
              ValueLoss(loss)
            else if (proposal.sensitive == null && proposal.template == null)
              ProposedChanges(
                workspace: cards.workspace,
                proposal: proposal,
                onCount: (count) => setState(() => _count = count),
              ),
          ],
        ],
        then: _then,
        about: preview != null,
        lasting: asksAgain,
        refusal: AskAnswer('Decline', (_) => cards.denyProposal(proposal)),
        main: AskAnswer(asksAgain ? 'Allow…' : 'Allow', _allow),
      ),
    );
  }

  static bool _asksAgain(BridgeProposal asked) =>
      asked.loss != null ||
      asked.sensitive == .deletion ||
      asked.sensitive == .permission;

  Future<String?> _allow(BuildContext context) async {
    var asked = proposal;
    var changed = false;
    while (true) {
      if (_asksAgain(asked) &&
          (!context.mounted ||
              !await _sure(context, asked, changed: changed))) {
        return null;
      }
      final (:settled, :failure) = await cards.approve(
        asked,
        busy: (agents, work) {
          if (context.mounted) unawaited(tellWork(context, agents, work));
        },
      );
      if (settled || !mounted) return failure;
      final now = await cards.proposalNow(asked.id);
      if (now == null || !mounted) return null;
      asked = now;
      changed = true;
    }
  }

  Future<bool> _sure(
    BuildContext context,
    BridgeProposal asked, {
    required bool changed,
  }) {
    final loss = asked.loss;
    return confirmDanger(
      context,
      title: loss != null
          ? 'Allow this change of values?'
          : asked.moves
          ? 'Allow this move?'
          : asked.sensitive == .deletion
          ? 'Allow this deletion?'
          : 'Allow this permission change?',
      action: 'Allow',
      text: [
        if (changed) 'The values have changed since you looked.',
        asked.description,
      ].join('\n\n'),
      more: [if (loss != null) ValueLoss(loss)],
    );
  }
}
