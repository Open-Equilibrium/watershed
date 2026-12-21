import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../rust/api/agents.dart';
import '../rust/api/session.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/roles.dart' show agentRoleOf;
import '../workspace/workspace_state.dart';
import 'agent_dialogs.dart';
import 'agents_section.dart' show AgentIcon;
import 'instruction_list.dart';
import 'session_card_rows.dart';
import 'set_picker.dart';
import 'start_page.dart' show permissionsText;

class AgentSection extends StatefulWidget {
  const AgentSection({
    super.key,
    required this.state,
    this.workspace,
    this.sourceOpener,
    required this.hosted,
    required this.divided,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final SourceOpener? sourceOpener;
  final HostAgent hosted;
  final bool divided;

  @override
  State<AgentSection> createState() => _AgentSectionState();
}

class _AgentSectionState extends State<AgentSection> {
  String? _instructions;
  int _reads = 0;

  AgentsState get agents => widget.state.agents;

  ValueNotifier<List<BridgeAgentChange>>? _changes;

  @override
  void initState() {
    super.initState();
    _attach(widget.state);
    _read();
  }

  @override
  void didUpdateWidget(AgentSection old) {
    super.didUpdateWidget(old);
    final switched = old.state != widget.state;
    if (switched) {
      _detach(old.state);
      _attach(widget.state);
    }
    if (switched || old.hosted.agent.id != widget.hosted.agent.id) _read();
  }

  @override
  void dispose() {
    _detach(widget.state);
    super.dispose();
  }

  void _attach(SessionState state) {
    state.current.addListener(_bind);
    state.agents.open.addListener(_read);
    _bind();
  }

  void _detach(SessionState state) {
    state.current.removeListener(_bind);
    state.agents.open.removeListener(_read);
    _changes?.removeListener(_read);
    _changes = null;
  }

  void _bind() {
    _changes?.removeListener(_read);
    _changes = agents.changes..addListener(_read);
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
    final faint = TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall);
    final link = TextStyle(color: ws.accent, fontSize: WsMetrics.fsSmall);
    final earlier = [
      for (final thread in agent.threads)
        if (thread != agent.thread) thread,
    ];
    final local = widget.hosted.address == null && Platform.isMacOS;
    final grouped = widget.state.thread.tools.sets != null;
    final instructionsRow = CardRow(
      onTap: () => showEditInstructions(context, agents),
      children: [
        Expanded(
          child: Text(
            grouped ? 'This agent' : 'Instructions',
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
        Text('Edit', style: link),
      ],
    );
    final instructionsText = Padding(
      padding: const EdgeInsets.fromLTRB(10, 0, 10, WsMetrics.space2),
      child: Text(
        _summary,
        key: const Key('agent-instructions'),
        maxLines: 3,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
      ),
    );
    final section = CardSection(
      divided: widget.divided,
      children: [
        const CardHeading(title: 'Agent'),
        CardRow(
          onTap: () =>
              unawaited(showRenameAgent(context, agents, widget.hosted)),
          children: [
            const Text('Name'),
            Expanded(
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: WsMetrics.space2,
                children: [
                  Tooltip(
                    message: 'Change icon',
                    child: InkWell(
                      key: const Key('agent icon'),
                      customBorder: const CircleBorder(),
                      focusColor: ws.glassHighlightRim,
                      onTap: () => unawaited(
                        showAgentIcon(context, agents, widget.hosted),
                      ),
                      child: AgentIcon(title: agent.title, icon: agent.icon),
                    ),
                  ),
                  Flexible(
                    child: Text(
                      agent.named ? agent.title : 'Not named yet',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: faint,
                    ),
                  ),
                ],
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
          onSelect: (model) => unawaited(agents.setModel(model)),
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
          onSelect: (permissions) =>
              unawaited(agents.setPermissions(permissions)),
        ),
        if (grouped) AgentSetRow(state: widget.state, hosted: widget.hosted),
        if (!grouped) ...[instructionsRow, instructionsText],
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
    if (!grouped) return section;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        section,
        InstructionList(
          thread: widget.state.thread,
          divided: true,
          openerOf: widget.sourceOpener,
          agentRow: instructionsRow,
          agentText: instructionsText,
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
        state.recent.value
            .where((listed) => listed.thread.id == id)
            .firstOrNull
            ?.thread
            .title ??
        id;
    return MenuButton<String>(
      onSelected: (id) => unawaited(
        state.openThread(id, address: hosted.address, root: hosted.agent.root),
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
