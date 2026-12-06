import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'input_lane.dart';
import 'project_picker.dart';

class StartPage extends StatelessWidget {
  const StartPage({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.startRoot,
    builder: (context, root, _) => Column(
      children: [
        const SizedBox(height: WsMetrics.space8),
        Expanded(
          child: Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space3,
              children: [
                Text(
                  root == null
                      ? 'What should we build?'
                      : 'What should we build in ${projectName(root)}?',
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.titleLarge
                      ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                ),
                ProjectMenu(state: state),
              ],
            ),
          ),
        ),
        const SizedBox(height: inputClearance),
      ],
    ),
  );
}

class StartChips extends StatelessWidget {
  const StartChips({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.model,
      state.providers,
      state.permissions,
      state.agents.composing,
      state.startRoot,
    ]),
    builder: (context, _) => Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      children: [
        if (!state.agents.composing.value && state.startRoot.value != null)
          WorkspaceMenu(state: state),
        RunOnMenu(state: state),
        ModelMenu(
          providers: state.providers.value,
          choice: state.model.value,
          onChanged: (next) => unawaited(state.setModel(next)),
        ),
        PermissionsMenu(
          value: state.permissions.value,
          onChanged: (next) => unawaited(state.setPermissions(next)),
        ),
      ],
    ),
  );
}

/// Where a new thread runs: the agent host it starts on, chosen here for it alone.
class RunOnMenu extends StatelessWidget {
  const RunOnMenu({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: state.startRoot,
    builder: (context, _) => MenuButton<String?>(
      tooltip: 'Agent host',
      entries: (choose) => [
        for (final address in state.hostAddresses)
          MenuRow(
            label: state.hostNameOf(address),
            checked: address == state.startAddress,
            onTap: () => choose(address),
          ),
      ],
      onSelected: (address) => unawaited(state.startOn(address)),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
        child: Text(
          'Run on ${state.hostNameOf(state.startAddress)}',
          style: TextStyle(
            fontSize: WsMetrics.fsSmall,
            color: context.ws.textMuted,
          ),
        ),
      ),
    ),
  );
}

class ProjectMenu extends StatelessWidget {
  const ProjectMenu({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.startRoot,
    builder: (context, root, _) => InkWell(
      key: const Key('start project'),
      borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      onTap: () => unawaited(pickProject(context, state)),
      child: _Chip(
        icon: root == null ? LucideIcons.folderOpen : LucideIcons.folder,
        label: root == null ? 'Choose project…' : projectName(root),
        menu: true,
      ),
    ),
  );
}

class WorkspaceMenu extends StatelessWidget {
  const WorkspaceMenu({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.newWorktree,
      state.base,
      state.worktree,
    ]),
    builder: (context, _) {
      final worktree = state.newWorktree.value;
      final base = state.base.value;
      final current = state.worktree.value == null
          ? 'Current checkout'
          : 'Current worktree';
      return Wrap(
        spacing: WsMetrics.space2,
        runSpacing: WsMetrics.space2,
        children: [
          MenuButton<bool>(
            tooltip: 'Workspace',
            onSelected: (next) => state.newWorktree.value = next,
            entries: (choose) => [
              MenuRow(label: current, onTap: () => choose(false)),
              MenuRow(label: 'New worktree', onTap: () => choose(true)),
            ],
            child: _Chip(
              icon: worktree ? LucideIcons.gitBranch : LucideIcons.folder,
              label: worktree ? 'New worktree' : current,
              menu: true,
            ),
          ),
          if (worktree) _BasePicker(state: state, base: base),
        ],
      );
    },
  );
}

class _BasePicker extends StatefulWidget {
  const _BasePicker({required this.state, required this.base});

  final SessionState state;
  final String? base;

  @override
  State<_BasePicker> createState() => _BasePickerState();
}

class _BasePickerState extends State<_BasePicker> {
  BridgeRefs? _refs;

  Future<void> _load(VoidCallback? open) async {
    final state = widget.state;
    final BridgeRefs refs;
    try {
      refs = await state.git.value.backend.refs('', limit: 200);
    } on Object catch (error) {
      state.notify(NoticeLevel.error, 'Could not read the branches: $error');
      return;
    }
    if (!mounted) return;
    setState(() => _refs = refs);
    open?.call();
  }

  @override
  Widget build(BuildContext context) => MenuButton<String>(
    onSelected: (name) => widget.state.base.value = name,
    entries: (choose) => [
      for (final ref in _refs?.refs ?? const [])
        MenuRow(label: ref.shown, onTap: () => choose(ref.name)),
    ],
    trigger: (open) => InkWell(
      borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      onTap: () => unawaited(_load(open)),
      child: _Chip(
        icon: LucideIcons.gitBranch,
        label: widget.base == null ? 'Select ref' : 'From ${widget.base}',
        menu: true,
      ),
    ),
  );
}

class ModelMenu extends StatelessWidget {
  const ModelMenu({
    super.key,
    required this.providers,
    required this.choice,
    required this.onChanged,
  });

  final List<BridgeProvider> providers;
  final BridgeModelChoice? choice;
  final ValueChanged<BridgeModelChoice> onChanged;

  @override
  Widget build(BuildContext context) {
    final current = choice;
    final model = current == null ? null : modelOf(providers, current);
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space2,
      children: [
        Flexible(
          child: MenuButton<BridgeModelChoice>(
            tooltip: 'Model',
            onSelected: onChanged,
            entries: (choose) => [
              for (final provider in providers)
                if (provider.models.isNotEmpty) ...[
                  MenuHeading(provider.name),
                  for (final entry in provider.models)
                    MenuRow(
                      label: entry.name,
                      onTap: provider.available
                          ? () => choose(
                              BridgeModelChoice(
                                instance: provider.instance,
                                model: entry.id,
                                optionIds: const [],
                                values: const [],
                              ),
                            )
                          : null,
                    ),
                ],
            ],
            child: _Chip(
              icon: LucideIcons.sparkles,
              label: model?.name ?? current?.model ?? 'Choose model',
              menu: true,
            ),
          ),
        ),
        if (current != null && model != null)
          for (final option in model.options)
            _EffortMenu(option: option, choice: current, onChanged: onChanged),
      ],
    );
  }
}

class _EffortMenu extends StatelessWidget {
  const _EffortMenu({
    required this.option,
    required this.choice,
    required this.onChanged,
  });

  final BridgeModelOption option;
  final BridgeModelChoice choice;
  final ValueChanged<BridgeModelChoice> onChanged;

  @override
  Widget build(BuildContext context) {
    final at = choice.optionIds.indexOf(option.id);
    final value = at < 0 ? option.default_ : choice.values[at];
    final picked = option.choices.indexOf(value ?? '');
    return MenuButton<String>(
      tooltip: option.label,
      onSelected: (id) => onChanged(_withValue(choice, option.id, id)),
      entries: (choose) => [
        for (final (index, id) in option.choices.indexed)
          MenuRow(label: option.labels[index], onTap: () => choose(id)),
      ],
      child: _Chip(
        icon: LucideIcons.slidersHorizontal,
        label: picked < 0 ? option.label : option.labels[picked],
        menu: true,
      ),
    );
  }
}

BridgeModelChoice _withValue(
  BridgeModelChoice choice,
  String optionId,
  String value,
) {
  final ids = [...choice.optionIds];
  final values = [...choice.values];
  final at = ids.indexOf(optionId);
  if (at < 0) {
    ids.add(optionId);
    values.add(value);
  } else {
    values[at] = value;
  }
  return BridgeModelChoice(
    instance: choice.instance,
    model: choice.model,
    optionIds: ids,
    values: values,
  );
}

BridgeModel? modelOf(
  List<BridgeProvider> providers,
  BridgeModelChoice choice,
) => providers
    .where((provider) => provider.instance == choice.instance)
    .expand((provider) => provider.models)
    .where((model) => model.id == choice.model)
    .firstOrNull;

String modelName(List<BridgeProvider> providers, BridgeModelChoice choice) =>
    modelOf(providers, choice)?.name ?? choice.model;

(String, String) permissionsText(BridgePermissions mode) => switch (mode) {
  BridgePermissions.supervised => (
    'Supervised',
    'Ask before commands and file changes.',
  ),
  BridgePermissions.autoAcceptEdits => (
    'Auto-accept edits',
    'Auto-approve edits, ask before other actions.',
  ),
  BridgePermissions.auto => (
    'Auto',
    'Supported providers approve routine actions; others still ask.',
  ),
  BridgePermissions.fullAccess => (
    'Full access',
    'Allow commands and edits without prompts.',
  ),
};

class PermissionsMenu extends StatelessWidget {
  const PermissionsMenu({
    super.key,
    required this.value,
    required this.onChanged,
  });

  final BridgePermissions value;
  final ValueChanged<BridgePermissions> onChanged;

  @override
  Widget build(BuildContext context) {
    return MenuButton<BridgePermissions>(
      tooltip: 'Permissions',
      onSelected: onChanged,
      width: 280,
      entries: (choose) => [
        for (final mode in BridgePermissions.values)
          MenuRow(
            label: permissionsText(mode).$1,
            detail: permissionsText(mode).$2,
            onTap: () => choose(mode),
          ),
      ],
      child: _Chip(
        icon: LucideIcons.shield,
        label: permissionsText(value).$1,
        menu: true,
      ),
    );
  }
}

class _Chip extends StatelessWidget {
  const _Chip({required this.icon, required this.label, this.menu = false});

  final IconData icon;
  final String label;
  final bool menu;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 28,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border.all(color: ws.borderStrong),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 13, color: ws.textMuted),
          const SizedBox(width: WsMetrics.space1),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                color: ws.textMuted,
                fontSize: WsMetrics.fsCompact,
              ),
            ),
          ),
          if (menu) ...[
            const SizedBox(width: WsMetrics.space1),
            Icon(LucideIcons.chevronDown, size: 13, color: ws.textFaint),
          ],
        ],
      ),
    );
  }
}
