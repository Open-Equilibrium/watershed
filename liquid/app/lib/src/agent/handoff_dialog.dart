import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/handoff.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/handoff_model.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

Future<void> handoffOpenThread(
  BuildContext context,
  SessionState state, {
  HandoffRequest? request,
}) async {
  final listed = state.thread.listed;
  if (listed == null) return;
  await handoffSession(
    context,
    state,
    listed,
    nameOf: (address) => state.hostLabel?.call(address) ?? 'Agent host',
    request: request,
  );
}

Future<void> handoffSession(
  BuildContext context,
  SessionState state,
  HostThread listed, {
  required String Function(String? address) nameOf,
  HandoffRequest? request,
}) async {
  final model = HandoffModel(
    source: listed.host,
    root: listed.root,
    threadId: listed.thread.id,
    sourceName: nameOf(listed.address),
    targetHost: state.targetHost,
    request: request,
    ready: () async {
      if ((await state.reread([listed]))[listed] case final error?) {
        throw error;
      }
    },
  );
  unawaited(model.load());
  await showOwnedDialog<void>(
    context: context,
    builder: (dialogContext) => HandoffDialog(
      model: model,
      agents: state.recent,
      agent: () => state.agents.movingWith(listed),
      onStarted: (label) {
        if (dialogContext.mounted) Navigator.of(dialogContext).pop();
        state.notify(.info, 'Moving the thread to $label.');
      },
      onFailed: (label, message) {
        if (dialogContext.mounted) Navigator.of(dialogContext).pop();
        state.notify(.error, 'Could not move the thread to $label: $message');
      },
    ),
  );
}

class const HandoffDialog({
  super.key,
  required final HandoffModel model,
  final Listenable? agents,
  final String? Function()? agent,
  required final void Function(String label) onStarted,
  required final void Function(String label, String message) onFailed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([model, agents]),
    builder: (context, _) {
      final selected = model.selected;
      final label = selected?.label;
      return ActionDialog(
        title: 'Continue on another agent host',
        actions: [
          PrimaryButton(
            label: label == null ? 'Move thread' : 'Move to $label',
            onPressed: model.canMove ? () => _start(label!) : null,
            disabledReason: selected == null
                ? 'Choose an agent host first'
                : model.needsProject && model.projectId == null
                ? 'Choose a project first'
                : null,
          ),
        ],
        children: [
          Text(
            'The thread moves with its conversation and its code, including commits you have not pushed and uncommitted changes. This copy becomes read-only.',
            style: compactStyle(context.ws.textMuted),
          ),
          if (agent?.call() case final agent?)
            Text(
              '$agent’s scheduled tasks managed by Liquid move with '
              'it, as do those that came with an earlier move and still wait. '
              'They are paused until you start them '
              '${switch (model.selected) {
                final there? => 'on ${there.label}',
                null => 'there',
              }}. '
              'Tasks created directly in T3 Code stay on ${model.sourceName} '
              'and may continue there.',
              style: compactStyle(context.ws.textMuted),
            ),
          _Machines(model: model),
          if (model.problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      );
    },
  );

  void _start(String label) {
    final model = this.model;
    model.start().then(
      (_) => onStarted(label),
      onError: (Object error) => onFailed(label, messageOf(error)),
    );
  }
}

class const _Machines({required final HandoffModel model})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (!model.loaded) {
      return Text(
        'Asking linked agent hosts…',
        style: compactStyle(ws.textFaint),
      );
    }
    if (model.options.isEmpty) {
      return Text(
        model.problem == null
            ? 'No linked agent host. Link one in Settings.'
            : '',
        style: compactStyle(ws.textFaint),
      );
    }
    final selected = model.selected;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        for (final option in model.options)
          _MachineRow(
            label: option.label,
            reason: option.reason,
            selected:
                identical(option, selected) ||
                (selected != null &&
                    selected.environmentId == option.environmentId),
            disabled: HandoffModel.disabled(option),
            onTap: () => model.select(option),
          ),
        if (selected != null && model.needsProject)
          _Projects(model: model, selected: selected),
        if (selected != null)
          _ConfigCheck(model: model, target: selected.label),
      ],
    );
  }
}

class const _MachineRow({
  required final String label,
  required final String? reason,
  required final bool selected,
  required final bool disabled,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      checked: selected,
      enabled: !disabled,
      inMutuallyExclusiveGroup: true,
      child: InkWell(
        onTap: disabled ? null : onTap,
        child: Padding(
          padding: const .symmetric(vertical: WsMetrics.space2),
          child: Row(
            crossAxisAlignment: .start,
            children: [
              Icon(
                selected ? LucideIcons.circleDot : LucideIcons.circle,
                size: 16,
                color: disabled ? ws.textFaint : ws.accent,
              ),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Text(
                      label,
                      style: compactStyle(
                        disabled ? ws.textFaint : ws.text,
                        .w600,
                      ),
                    ),
                    if (reason case final reason?)
                      Text(reason, style: smallStyle(ws.textFaint)),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _Projects({
  required final HandoffModel model,
  required final BridgeHandoffOption selected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final choices = selected.projectChoices;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Text('Choose a project', style: smallStyle(ws.textMuted)),
        for (final choice in choices)
          InkButton(
            selected: model.project?.id == choice.id,
            onTap: () => model.pickProject(choice),
            child: Padding(
              padding: const .symmetric(vertical: WsMetrics.space1),
              child: Text(
                '${choice.title} · ${choice.workspaceRoot}',
                style: smallStyle(
                  model.project?.id == choice.id ? ws.accent : ws.text,
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class const _ConfigCheck({
  required final HandoffModel model,
  required final String target,
}) extends StatefulWidget {
  @override
  State<_ConfigCheck> createState() => _ConfigCheckState();
}

class _ConfigCheckState() extends State<_ConfigCheck> {
  bool _shown = false;

  @override
  Widget build(BuildContext context) {
    final model = widget.model;
    final differences = model.differences;
    final target = widget.target;
    final ws = context.ws;
    if (model.configurationProblem case final problem?) {
      return WarningNotice(
        'Could not read $target’s configuration: $problem',
        danger: true,
      );
    }
    if (differences.isEmpty) {
      return Text(
        '$target’s configuration matches ${model.sourceName}’s',
        style: smallStyle(ws.textFaint),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Text(
          '$target’s configuration differs: ${describeDifferences(differences)}',
          style: compactStyle(ws.text),
        ),
        Row(
          children: [
            const Spacer(),
            InkButton(
              expanded: _shown,
              onTap: () => setState(() => _shown = !_shown),
              child: Text(
                _shown ? 'Hide' : 'Show',
                style: TextStyle(color: ws.accent),
              ),
            ),
          ],
        ),
        if (_shown)
          Text(
            [
              for (final change in differences)
                '${change.name} (${_kindName(change.kind)}, ${change.direction.name})',
            ].join('\n'),
            style: smallStyle(ws.textMuted),
          ),
        Segments<bool>(
          options: [
            (false, 'Use $target’s'),
            (true, 'Bring ${model.sourceName}’s'),
          ],
          selected: model.bringConfiguration,
          onSelect: (bring) => model.bringConfiguration = bring,
          dense: true,
        ),
      ],
    );
  }
}

String describeDifferences(List<BridgeConfigChange> changes) {
  int count(BridgeConfigKind kind) =>
      changes.where((change) => change.kind == kind).length;
  return [
    if (count(.skill) > 0) plural(count(.skill), 'skill'),
    if (count(.mcpServer) > 0) plural(count(.mcpServer), 'MCP server'),
    for (final change in changes)
      if (change.kind == .instruction) change.name,
  ].join(', ');
}

String _kindName(BridgeConfigKind kind) => switch (kind) {
  .instruction => 'instruction',
  .skill => 'skill',
  .mcpServer => 'MCP server',
};
