import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/workspace.dart';
import '../workspace/host_names.dart';
import '../workspace/roles.dart' show agentRoleOf, roleSays;
import 'agent_card_frame.dart';
import 'agent_cards.dart';
import 'session_card_rows.dart';

enum GrantDuration(final String label) {
  thread('While this thread runs'),
  hour('For 1 hour'),
  tomorrow('Until tomorrow');

  int? until(DateTime now) => switch (this) {
    .thread => null,
    .hour => now.add(const Duration(hours: 1)).millisecondsSinceEpoch,
    .tomorrow => DateTime(
      now.year,
      now.month,
      now.day + 1,
    ).millisecondsSinceEpoch,
  };
}

class const GrantCard({
  super.key,
  required final AgentCards cards,
  required final BridgeAgentGrant grant,
  required final String name,
}) extends StatefulWidget {
  @override
  State<GrantCard> createState() => _GrantCardState();
}

class _GrantCardState() extends State<GrantCard> {
  String? _role;
  String? _area;
  GrantDuration _duration = .thread;

  @override
  Widget build(BuildContext context) => switch (widget.grant.state) {
    .requested => _asking(),
    .allowed when _over => const CardLine('Access ended after 7 days'),
    .allowed => _allowed(context),
    .unlinked => CardLine(
      'Access ended when '
      '${widget.cards.workspace.hostShown(widget.grant.host, widget.grant.hostName)} '
      'was unlinked',
    ),
    _ => const CardLine('Denied'),
  };

  Duration? get _left {
    final BridgeAgentGrant(:linked, :expires) = widget.grant;
    if (!linked || expires == null) return null;
    return DateTime.fromMillisecondsSinceEpoch(expires)
        .difference(widget.cards.state.clock());
  }

  bool get _over => _left != null && _left! <= .zero;

  Widget _asking() {
    final workspace = widget.cards.workspace;
    final role = _role ?? agentRoleOf(workspace, widget.grant.profile);
    return AgentCardFrame(
      title: '${widget.name} wants to work in your Workspace',
      actions: [
        SecondaryButton(
          label: 'Deny',
          onPressed: () => widget.cards.deny(widget.grant),
        ),
        PrimaryButton(
          label: 'Allow',
          onPressed: () => widget.cards.allow(
            widget.grant,
            role: role,
            area: _area,
            expires: _duration.until(widget.cards.state.clock()),
          ),
        ),
      ],
      children: [
        ListenableBuilder(
          listenable: .merge([
            workspace.roles,
            workspace.agentRoles,
            workspace.areas,
          ]),
          builder: (context, _) => Column(
            children: [
              CardChoice<String>(
                key: const Key('grant role'),
                label: 'Role',
                value: workspace.roleName(role),
                options: [
                  for (final known in workspace.roles.value)
                    if (widget.grant.offered.contains(known.id))
                      (known.id, known.setup.name),
                ],
                describe: (id) => roleSays(workspace, id),
                onSelect: (id) => setState(() => _role = id),
              ),
              CardChoice<String?>(
                key: const Key('grant area'),
                label: 'Area',
                value: _nameOfArea(_area) ?? 'All areas',
                options: [
                  (null, 'All areas'),
                  for (final area in workspace.areas.value)
                    (area.id, area.name),
                ],
                onSelect: (id) => setState(() => _area = id),
              ),
            ],
          ),
        ),
        CardChoice<GrantDuration>(
          key: const Key('grant duration'),
          label: 'Duration',
          value: _duration.label,
          options: [
            for (final duration in GrantDuration.values)
              (duration, duration.label),
          ],
          onSelect: (duration) => setState(() => _duration = duration),
        ),
      ],
    );
  }

  Widget _allowed(BuildContext context) {
    final grant = widget.grant;
    final area = _nameOfArea(grant.area);
    final role = widget.cards.workspace.roleName(grant.role ?? '');
    final until = grant.expires;
    final text = [
      'Allowed as $role${area == null ? '' : ' in $area'}',
      if (_left case final left?)
        formatTimeLeft(left)
      else if (until == null)
        'while this thread runs'
      else
        'until ${formatClockMs(until)}',
    ].join(' · ');
    return CardLine(
      text,
      action: GhostButton(
        key: const Key('revoke grant'),
        label: 'Revoke',
        onPressed: () => _revoke(context),
      ),
    );
  }

  String? _nameOfArea(String? id) => widget.cards.workspace.areas.value
      .where((known) => known.id == id)
      .firstOrNull
      ?.name;

  Future<void> _revoke(BuildContext context) async {
    final name = widget.name;
    final revoke = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Revoke $name’s access?',
        action: 'Revoke',
        children: [
          Text(
            '$name stops working in your Workspace from this thread.'
            '${widget.grant.linked ? '' : ' It can ask again.'}',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (revoke == true) await widget.cards.revoke(widget.grant);
  }
}
