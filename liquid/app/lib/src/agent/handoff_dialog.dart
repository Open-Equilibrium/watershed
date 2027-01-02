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

Future<void> handoffOpenThread(BuildContext context, SessionState state) async {
  final listed = state.thread.listed;
  if (listed != null) await handoffSession(context, state, listed);
}

HandoffModel handoffModelOf(
  SessionState state,
  HostThread listed, {
  HandoffRequest? request,
}) => HandoffModel(
  source: listed.host,
  root: listed.root,
  threadId: listed.thread.id,
  sourceName: state.hostLabel?.call(listed.address) ?? 'Agent host',
  targetHost: state.targetHost,
  request: request,
  ready: () async {
    if ((await state.reread([listed]))[listed] case final error?) {
      throw error;
    }
  },
);

String moveFailure(String label, Object error) =>
    'Could not move the thread to $label: ${messageOf(error)}';

const moveTakesAlong =
    'The thread moves with its conversation and its code, including commits '
    'you have not pushed and uncommitted changes. This copy becomes read-only.';

String movesWith(String agent, HandoffModel model) =>
    '$agent’s scheduled tasks managed by Liquid move with it, as do those that '
    'came with an earlier move and still wait. They are paused until you start '
    'them ${switch (model.selected) {
      final there? => 'on ${there.label}',
      null => 'there',
    }}. Tasks created directly in T3 Code stay on ${model.sourceName} and may '
    'continue there.';

String? configurationNote(HandoffModel model, String target) =>
    switch ((model.configurationProblem, model.differences)) {
      (final problem?, _) => 'Could not read $target’s configuration: $problem',
      (_, final differences) when differences.isNotEmpty =>
        '$target’s configuration differs: ${describeDifferences(differences)}',
      _ => model.comparing,
    };

Future<void> handoffSession(
  BuildContext context,
  SessionState state,
  HostThread listed, {
  HandoffModel? asked,
}) async {
  final model = asked ?? handoffModelOf(state, listed);
  if (asked == null) unawaited(model.load());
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
      onFailed: (label, error) {
        if (dialogContext.mounted) Navigator.of(dialogContext).pop();
        state.notify(.error, moveFailure(label, error));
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
  required final void Function(String label, Object error) onFailed,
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
            onPressed: model.blocked == null ? () => _start(label!) : null,
            disabledReason: model.blocked,
          ),
        ],
        children: [
          Text(moveTakesAlong, style: compactStyle(context.ws.textMuted)),
          if (agent?.call() case final agent?)
            Text(
              movesWith(agent, model),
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
      onError: (Object error) => onFailed(label, error),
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
            disabled: model.starting || HandoffModel.disabled(option),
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
  required final HandoffOption selected,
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
            onTap: model.starting ? null : () => model.pickProject(choice),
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
    final note = configurationNote(model, target);
    if (model.configurationProblem != null) {
      return WarningNotice(note!, danger: true);
    }
    if (differences.isEmpty) {
      return Text(
        note ?? '$target’s configuration matches ${model.sourceName}’s',
        style: smallStyle(ws.textFaint),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Text(note!, style: compactStyle(ws.text)),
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
          disabledReason: (_) => model.starting ? model.blocked : null,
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
