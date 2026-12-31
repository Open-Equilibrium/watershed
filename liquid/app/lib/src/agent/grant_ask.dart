import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../workspace/host_names.dart';
import '../workspace/roles.dart' show agentRoleOf, roleManages, roleSays;
import '../workspace/workspace_state.dart';
import 'agent_ask.dart';
import 'agent_cards.dart';
import 'session_card_rows.dart';

enum GrantDuration(final String label, final String ends) {
  thread('While this thread runs', 'Access ends with this thread.'),
  hour('For 1 hour', 'Access ends in 1 hour.'),
  tomorrow('Until tomorrow', 'Access ends at midnight.');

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

String? _areaName(WorkspaceState workspace, String? id) => id == null
    ? 'All areas'
    : workspace.areas.value.where((known) => known.id == id).firstOrNull?.name;

String _where(WorkspaceState workspace, String? id) => id == null
    ? ' in all Areas'
    : switch (_areaName(workspace, id)) {
        final name? => ' in $name',
        null => '',
      };

class GrantAsk(final AgentCards cards, final BridgeAgentGrant grant)
    extends StatefulWidget
    with AskCard {
  this : super(key: ValueKey('grant ${grant.host} ${grant.thread}'));

  @override
  AskHead get head => cards.headOf(
    'grant ${grant.host} ${grant.thread}',
    LucideIcons.library,
    'Workspace access',
    grant.host,
    grant.thread,
  );

  @override
  String get news => 'wants to work in your Workspace';

  @override
  State<GrantAsk> createState() => _GrantAskState();
}

class _GrantAskState() extends State<GrantAsk> {
  String? _role;
  String? _area;
  GrantDuration _duration = .thread;

  @override
  Widget build(BuildContext context) {
    final GrantAsk(:cards, :grant, :head) = widget;
    final workspace = cards.workspace;
    return ListenableBuilder(
      listenable: .merge([
        workspace.roles,
        workspace.agentRoles,
        workspace.areas,
      ]),
      builder: (context, _) {
        final area = _areaName(workspace, _area);
        final role = _role ?? agentRoleOf(workspace, grant.profile);
        return AgentAskCard(
          head,
          AgentAsk(
            box: [
              CardChoice<String>(
                key: const Key('grant role'),
                label: 'Role',
                value: workspace.roleName(role),
                options: [
                  for (final known in workspace.roles.value)
                    if (grant.offered.contains(known.id))
                      (known.id, known.setup.name),
                ],
                describe: (id) => roleSays(workspace, id),
                onSelect: (id) => setState(() => _role = id),
              ),
              CardChoice<String?>(
                key: const Key('grant area'),
                label: 'Area',
                value: area ?? 'Choose',
                options: [
                  (null, 'All areas'),
                  for (final area in workspace.areas.value)
                    (area.id, area.name),
                ],
                onSelect: (id) => setState(() => _area = id),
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
            then: [
              '${head.asker} works as “${workspace.roleName(role)}”'
                  '${_where(workspace, _area)}.',
              ?roleSays(workspace, role),
              _duration.ends,
            ].join(' '),
            lasting: roleManages(workspace, role),
            refusal: AskAnswer('Decline', (_) => cards.deny(grant)),
            main: AskAnswer(
              'Allow',
              blocked: area == null ? 'This Area is gone. Choose one.' : null,
              (_) => cards.allow(
                grant,
                role: role,
                area: _area,
                expires: _duration.until(cards.state.clock()),
              ),
            ),
          ),
        );
      },
    );
  }
}

class const GrantLine({
  super.key,
  required final AgentCards cards,
  required final BridgeAgentGrant grant,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeAgentGrant(:state, :host, :hostName, :linked, :expires) = grant;
    final workspace = cards.workspace;
    final left = !linked || expires == null
        ? null
        : DateTime.fromMillisecondsSinceEpoch(expires)
              .difference(cards.state.clock());
    if (state != .allowed || left != null && left <= .zero) {
      final how = switch (state) {
        .allowed => 'Ended after 7 days',
        .unlinked =>
          'Ended when ${workspace.hostShown(host, hostName)} was unlinked',
        _ => 'Declined',
      };
      return AskLine('Workspace access · $how', done: false);
    }
    final until = left != null
        ? ' · ${formatTimeLeft(left)}'
        : expires == null
        ? ' while this thread runs'
        : ' until ${formatClockMs(expires)}';
    return AskLine(
      'Workspace access · ${workspace.roleName(grant.role ?? '')}'
      '${_where(workspace, grant.area)}$until',
      done: true,
      action: GhostButton(
        key: const Key('revoke grant'),
        label: 'Revoke',
        onPressed: () => _revoke(context),
      ),
    );
  }

  Future<void> _revoke(BuildContext context) async {
    final name = cards.nameOf(cards.keyOf(grant.host, grant.thread)!);
    final revoke = await confirmDanger(
      context,
      title: 'Revoke $name’s access?',
      action: 'Revoke',
      text:
          '$name stops working in your Workspace from this thread.'
          '${grant.linked ? '' : ' It can ask again.'}',
    );
    if (revoke) await cards.revoke(grant);
  }
}
