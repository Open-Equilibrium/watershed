import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/handoff.dart';
import '../session/handoff_model.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// Opens "Continue on another machine" for [listed], as T3 Code's thread menu does.
Future<void> handoffSession(
  BuildContext context,
  SessionState state,
  HostThread listed, {
  required String Function(String? address) nameOf,
}) async {
  final source = state.hostOf(listed.address);
  if (source == null) {
    state.notify(
      NoticeLevel.error,
      'Could not move the thread: its agent host does not answer.',
    );
    return;
  }
  final model = HandoffModel(
    source: source,
    root: listed.root,
    threadId: listed.thread.id,
    sourceName: nameOf(listed.address),
    targetHost: state.targetHost,
  );
  unawaited(model.load());
  await showDialog<void>(
    context: context,
    builder: (dialogContext) => HandoffDialog(
      model: model,
      onStarted: (label) {
        Navigator.of(dialogContext).pop();
        state.notify(NoticeLevel.info, 'Moving the thread to $label.');
      },
      onFailed: (label, message) {
        Navigator.of(dialogContext).pop();
        state.notify(
          NoticeLevel.error,
          'Could not move the thread to $label: $message',
        );
      },
    ),
  );
}

class HandoffDialog extends StatelessWidget {
  const HandoffDialog({
    super.key,
    required this.model,
    required this.onStarted,
    required this.onFailed,
  });

  final HandoffModel model;
  final void Function(String label) onStarted;
  final void Function(String label, String message) onFailed;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: model,
    builder: (context, _) {
      final selected = model.selected;
      final label = selected?.label;
      return ActionDialog(
        title: 'Continue on another agent host',
        cancelled: () => Navigator.of(context).pop(),
        actions: [
          SecondaryButton(
            label: 'Cancel',
            onPressed: () => Navigator.of(context).pop(),
          ),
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
            style: TextStyle(
              color: context.ws.textMuted,
              fontSize: WsMetrics.fsCompact,
            ),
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

class _Machines extends StatelessWidget {
  const _Machines({required this.model});

  final HandoffModel model;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (!model.loaded) {
      return Text(
        'Asking linked agent hosts…',
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsCompact),
      );
    }
    if (model.options.isEmpty) {
      return Text(
        model.problem == null
            ? 'No linked agent host. Link one in Settings.'
            : '',
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsCompact),
      );
    }
    final selected = model.selected;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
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

class _MachineRow extends StatelessWidget {
  const _MachineRow({
    required this.label,
    required this.reason,
    required this.selected,
    required this.disabled,
    required this.onTap,
  });

  final String label;
  final String? reason;
  final bool selected;
  final bool disabled;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InkWell(
      onTap: disabled ? null : onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(
              selected ? LucideIcons.circleDot : LucideIcons.circle,
              size: 16,
              color: disabled ? ws.textFaint : ws.accent,
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    label,
                    style: TextStyle(
                      color: disabled ? ws.textFaint : ws.text,
                      fontWeight: FontWeight.w600,
                      fontSize: WsMetrics.fsCompact,
                    ),
                  ),
                  if (reason case final reason?)
                    Text(
                      reason,
                      style: TextStyle(
                        color: ws.textFaint,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Projects extends StatelessWidget {
  const _Projects({required this.model, required this.selected});

  final HandoffModel model;
  final BridgeHandoffOption selected;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final choices = selected.projectChoices;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        Text(
          'Choose a project',
          style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
        ),
        for (final choice in choices)
          InkWell(
            onTap: () => model.pickProject(choice),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
              child: Text(
                '${choice.title} · ${choice.workspaceRoot}',
                style: TextStyle(
                  color: model.project?.id == choice.id ? ws.accent : ws.text,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// Liquid's own step: the configuration difference with the chosen machine (ADR-0308).
class _ConfigCheck extends StatefulWidget {
  const _ConfigCheck({required this.model, required this.target});

  final HandoffModel model;
  final String target;

  @override
  State<_ConfigCheck> createState() => _ConfigCheckState();
}

class _ConfigCheckState extends State<_ConfigCheck> {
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
        style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        Text(
          '$target’s configuration differs: ${describeDifferences(differences)}',
          style: TextStyle(color: ws.text, fontSize: WsMetrics.fsCompact),
        ),
        Row(
          children: [
            const Spacer(),
            InkWell(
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
            style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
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
    if (count(BridgeConfigKind.skill) > 0)
      plural(count(BridgeConfigKind.skill), 'skill'),
    if (count(BridgeConfigKind.mcpServer) > 0)
      plural(count(BridgeConfigKind.mcpServer), 'MCP server'),
    for (final change in changes)
      if (change.kind == BridgeConfigKind.instruction) change.name,
  ].join(', ');
}

String _kindName(BridgeConfigKind kind) => switch (kind) {
  BridgeConfigKind.instruction => 'instruction',
  BridgeConfigKind.skill => 'skill',
  BridgeConfigKind.mcpServer => 'MCP server',
};
