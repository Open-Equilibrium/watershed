import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../rust/api/session.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/roles.dart' show agentRoleOf;
import '../workspace/workspace_state.dart';
import 'agent_dialogs.dart';
import 'session_card_rows.dart';

const permissionNames = {
  BridgePermissions.supervised: 'Approval required',
  BridgePermissions.autoAcceptEdits: 'Auto-accept edits',
  BridgePermissions.auto: 'Auto',
  BridgePermissions.fullAccess: 'Full access',
};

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

class _AgentSectionState extends State<AgentSection> {
  String? _instructions;
  int _reads = 0;

  AgentsState get agents => widget.state.agents;

  @override
  void initState() {
    super.initState();
    agents.changes.addListener(_read);
    _read();
  }

  @override
  void didUpdateWidget(AgentSection old) {
    super.didUpdateWidget(old);
    final switched = old.state != widget.state;
    if (switched) {
      old.state.agents.changes.removeListener(_read);
      agents.changes.addListener(_read);
    }
    if (switched || old.hosted.agent.id != widget.hosted.agent.id) _read();
  }

  @override
  void dispose() {
    agents.changes.removeListener(_read);
    super.dispose();
  }

  void _read() {
    final read = ++_reads;
    unawaited(
      agents.instructions().then((text) {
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
    final faint = TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall);
    final link = TextStyle(color: ws.accent, fontSize: WsMetrics.fsSmall);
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
          onTap: () => unawaited(showRenameAgent(context, agents)),
          children: [
            const Flexible(
              child: Text('Name', maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
            Expanded(
              child: Text(
                agent.named ? agent.name : 'Not named yet',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.end,
                style: faint,
              ),
            ),
            Text('Rename', style: link),
          ],
        ),
        _Choice<BridgeModelChoice>(
          label: 'Model',
          value: agent.model.model,
          options: [
            for (final provider in widget.state.providers.value)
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
          onSelect: (model) => unawaited(agents.setModel(model)),
        ),
        if (widget.workspace case final workspace?)
          ListenableBuilder(
            listenable: Listenable.merge([
              workspace.roles,
              workspace.agentRoles,
            ]),
            builder: (context, _) => _Choice<String>(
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
        _Choice<BridgePermissions>(
          label: 'Permissions',
          value: permissionNames[agent.permissions] ?? '',
          options: [
            for (final MapEntry(:key, :value) in permissionNames.entries)
              (key, value),
          ],
          onSelect: (permissions) =>
              unawaited(agents.setPermissions(permissions)),
        ),
        CardRow(
          onTap: () => unawaited(showEditInstructions(context, agents)),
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
            style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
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

class _Choice<T> extends StatelessWidget {
  const _Choice({
    required this.label,
    required this.value,
    required this.options,
    required this.onSelect,
  });

  final String label;
  final String value;
  final List<(T, String)> options;
  final ValueChanged<T> onSelect;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MenuButton<T>(
      onSelected: onSelect,
      entries: (choose) => [
        for (final (option, name) in options)
          MenuRow(
            label: name,
            checked: name == value,
            onTap: () => choose(option),
          ),
      ],
      trigger: (open) => CardRow(
        onTap: open,
        children: [
          Flexible(
            child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          Expanded(
            child: Row(
              mainAxisAlignment: MainAxisAlignment.end,
              spacing: WsMetrics.space1,
              children: [
                Flexible(
                  child: Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    textAlign: TextAlign.end,
                    style: TextStyle(
                      color: ws.textFaint,
                      fontSize: WsMetrics.fsSmall,
                    ),
                  ),
                ),
                Icon(
                  LucideIcons.chevronDown,
                  size: WsMetrics.iconSm,
                  color: ws.textFaint,
                ),
              ],
            ),
          ),
        ],
      ),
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
        state.recent.value
            .where((listed) => listed.thread.id == id)
            .firstOrNull
            ?.thread
            .title ??
        id;
    return MenuButton<String>(
      onSelected: (id) => unawaited(
        state.open(id, address: hosted.address, root: hosted.agent.root),
      ),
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
          Text(
            '${earlier.length}',
            style: TextStyle(color: ws.accent, fontSize: WsMetrics.fsSmall),
          ),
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
