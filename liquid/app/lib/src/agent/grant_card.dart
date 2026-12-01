import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/roles.dart' show agentRoleOf;
import 'agent_cards.dart';
import 'session_card_rows.dart';

enum GrantDuration {
  thread('While this thread runs'),
  hour('For 1 hour'),
  tomorrow('Until tomorrow');

  const GrantDuration(this.label);

  final String label;

  int? until(DateTime now) => switch (this) {
    GrantDuration.thread => null,
    GrantDuration.hour =>
      now.add(const Duration(hours: 1)).millisecondsSinceEpoch,
    GrantDuration.tomorrow => DateTime(
      now.year,
      now.month,
      now.day + 1,
    ).millisecondsSinceEpoch,
  };
}

class GrantCard extends StatefulWidget {
  const GrantCard({
    super.key,
    required this.cards,
    required this.grant,
    required this.name,
  });

  final AgentCards cards;
  final BridgeAgentGrant grant;
  final String name;

  @override
  State<GrantCard> createState() => _GrantCardState();
}

class _GrantCardState extends State<GrantCard> {
  String? _role;
  String? _area;
  GrantDuration _duration = GrantDuration.thread;

  @override
  Widget build(BuildContext context) => switch (widget.grant.state) {
    BridgeGrantState.requested => _asking(context),
    BridgeGrantState.allowed => _allowed(context),
    _ => _line(context, 'Denied'),
  };

  Widget _asking(BuildContext context) {
    final ws = context.ws;
    final workspace = widget.cards.workspace;
    final role = _role ?? agentRoleOf(workspace, widget.grant.profile);
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Text(
            '${widget.name} wants to work in your Workspace',
            style: Theme.of(context).textTheme.labelMedium,
          ),
          ListenableBuilder(
            listenable: Listenable.merge([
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
                      (known.id, known.setup.name),
                  ],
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
          Row(
            children: [
              Icon(LucideIcons.shield, size: 12, color: ws.warning),
              const SizedBox(width: WsMetrics.space2),
              Text(
                'Waiting for approval',
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
              const Spacer(),
              SecondaryButton(
                label: 'Deny',
                onPressed: () => widget.cards.deny(widget.grant),
              ),
              const SizedBox(width: WsMetrics.space2),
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
          ),
        ],
      ),
    );
  }

  Widget _allowed(BuildContext context) {
    final grant = widget.grant;
    final area = _nameOfArea(grant.area);
    final role = widget.cards.workspace.roleName(grant.role ?? '');
    final until = grant.expires;
    final text = [
      'Allowed as $role${area == null ? '' : ' in $area'}',
      until == null
          ? 'while this thread runs'
          : 'until ${formatClockMs(until)}',
    ].join(' · ');
    return _line(context, text, revoke: () => _revoke(context));
  }

  String? _nameOfArea(String? id) => widget.cards.workspace.areas.value
      .where((known) => known.id == id)
      .firstOrNull
      ?.name;

  Future<void> _revoke(BuildContext context) async {
    final name = widget.name;
    final revoke = await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Revoke $name’s access?',
        action: 'Revoke',
        children: [
          Text(
            '$name stops working in your Workspace from this thread. It can ask again.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (revoke == true) await widget.cards.revoke(widget.grant);
  }

  Widget _line(BuildContext context, String text, {VoidCallback? revoke}) {
    final ws = context.ws;
    return Row(
      children: [
        Expanded(
          child: Text(
            text,
            style: TextStyle(
              color: ws.textMuted,
              fontSize: WsMetrics.fsCompact,
            ),
          ),
        ),
        if (revoke != null)
          GhostButton(
            key: const Key('revoke grant'),
            label: 'Revoke',
            onPressed: revoke,
          ),
      ],
    );
  }
}
