import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../listening.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../rust/api/session.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_icon.dart';
import '../workspace/roles.dart' show agentRoleOf;
import '../workspace/workspace_state.dart';
import 'agent_dialogs.dart';
import 'session_card_rows.dart';
import 'permissions_menu.dart' show permissionsText;

class AgentSection extends StatefulWidget {
  const AgentSection({
    super.key,
    required this.state,
    this.workspace,
    required this.hosted,
    required this.divided,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final HostAgent hosted;
  final bool divided;

  @override
  State<AgentSection> createState() => _AgentSectionState();
}

class _AgentSectionState extends State<AgentSection> with Listening {
  String? _instructions;
  int _reads = 0;

  AgentsState get agents => widget.state.agents;

  @override
  void initState() {
    super.initState();
    listen(agents.open, _read);
    listen(agents.changes, _read);
    _read();
  }

  void _read() {
    final read = ++_reads;
    unawaited(
      agents.instructions(widget.hosted).then((text) {
        if (mounted && read == _reads) setState(() => _instructions = text);
      }),
    );
  }

  String get _summary {
    final lines = (_instructions ?? '')
        .split('\n')
        .where((line) => line.trim().isNotEmpty && !line.startsWith('# '))
        .toList();
    return lines.isEmpty ? 'No instructions yet' : lines.take(3).join('\n');
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final agent = widget.hosted.agent;
    final faint = smallStyle(ws.textFaint);
    final link = smallStyle(ws.accent);
    final earlier = [
      for (final thread in agent.threads)
        if (thread != agent.thread) thread,
    ];
    final local = widget.hosted.address == null && Platform.isMacOS;
    return CardSection(
      divided: widget.divided,
      children: [
        const CardHeading(title: 'Agent'),
        CardRow(
          onTap: () =>
              unawaited(showRenameAgent(context, agents, widget.hosted)),
          children: [
            const Flexible(
              child: Text('Name', maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
            TitleIconButton(
              state: widget.workspace,
              icon: agent.icon,
              shown: true,
              onIcon: (icon) =>
                  agents.update(widget.hosted, 'change the icon', icon: icon),
            ),
            Expanded(
              child: Text(
                agent.named ? agent.title : 'Not named yet',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.end,
                style: faint,
              ),
            ),
            Text('Rename', style: link),
          ],
        ),
        CardChoice<BridgeModelChoice>(
          label: 'Model',
          value: agent.model.model,
          options: [
            for (final provider in widget.state.thread.providers.value)
              if (provider.available)
                for (final model in provider.models)
                  (
                    BridgeModelChoice(
                      instance: provider.instance,
                      model: model.id,
                      optionIds: const [],
                      values: const [],
                    ),
                    '${provider.name} · ${model.name}',
                  ),
          ],
          onSelect: (model) => unawaited(
            agents.update(widget.hosted, 'change the model', model: model),
          ),
        ),
        if (widget.workspace case final workspace?)
          ListenableBuilder(
            listenable: Listenable.merge([
              workspace.roles,
              workspace.agentRoles,
            ]),
            builder: (context, _) => CardChoice<String>(
              label: 'Workspace Role',
              value: workspace.roleName(agentRoleOf(workspace, agent.id)),
              options: [
                for (final role in workspace.roles.value)
                  (role.id, role.setup.name),
              ],
              onSelect: (role) => unawaited(
                workspace
                    .apply(
                      mutation(
                        BridgeMutationKind.setAgentRole,
                        agent: agent.id,
                        role: role,
                      ),
                    )
                    .then<void>((_) {}, onError: (Object _) {}),
              ),
            ),
          ),
        CardChoice<BridgePermissions>(
          label: 'Permissions',
          value: permissionsText(agent.permissions).$1,
          options: [
            for (final mode in BridgePermissions.values)
              (mode, permissionsText(mode).$1),
          ],
          onSelect: (permissions) => unawaited(
            agents.update(
              widget.hosted,
              'change the permissions',
              permissions: permissions,
            ),
          ),
        ),
        CardRow(
          onTap: () => showEditInstructions(context, agents, widget.hosted),
          children: [
            const Expanded(
              child: Text(
                'Instructions',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            Text('Edit', style: link),
          ],
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 0, 10, WsMetrics.space2),
          child: Text(
            _summary,
            key: const Key('agent-instructions'),
            maxLines: 3,
            overflow: TextOverflow.ellipsis,
            style: smallStyle(ws.textMuted),
          ),
        ),
        CardRow(
          onTap: local
              ? () => unawaited(Process.run('open', [agent.memory]))
              : null,
          children: [
            const Expanded(
              child: Text(
                'Memory',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (local) Text('Show in Finder', style: link),
          ],
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 0, 10, WsMetrics.space2),
          child: Text(
            agent.memory,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: monoStyle(context, color: ws.textFaint),
          ),
        ),
        if (earlier.isNotEmpty)
          _Earlier(
            state: widget.state,
            hosted: widget.hosted,
            earlier: earlier,
          ),
      ],
    );
  }
}

class _Earlier extends StatelessWidget {
  const _Earlier({
    required this.state,
    required this.hosted,
    required this.earlier,
  });

  final SessionState state;
  final HostAgent hosted;
  final List<String> earlier;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    String title(String id) =>
        state.listedThread(id, hosted.host)?.thread.title ?? id;
    return MenuButton<String>(
      onSelected: (id) => unawaited(state.agents.show(hosted, id)),
      entries: (choose) => [
        for (final id in earlier)
          MenuRow(label: title(id), onTap: () => choose(id)),
      ],
      trigger: (open) => CardRow(
        onTap: open,
        children: [
          const Expanded(
            child: Text(
              'Earlier threads',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          Text('${earlier.length}', style: smallStyle(ws.accent)),
          Icon(
            LucideIcons.chevronRight,
            size: WsMetrics.iconSm,
            color: ws.accent,
          ),
        ],
      ),
    );
  }
}
