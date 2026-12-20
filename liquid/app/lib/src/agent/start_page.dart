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
import 'git_actions.dart';
import 'input_lane.dart';
import 'issue_picker.dart';
import 'model_picker.dart';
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

const _maxChipWidth = 240.0;

class ComposerChips extends StatelessWidget {
  const ComposerChips({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.thread.model,
      state.thread.providers,
      state.thread.favorites,
      state.thread.permissions,
      state.thread.status,
    ]),
    builder: (context, _) {
      final permissions = state.thread.permissions.value;
      final note = state.thread.status.value == RunStatus.idle
          ? null
          : 'Applies from your next message';
      return SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _maxChipWidth),
              child: ModelMenu(
                providers: state.thread.providers.value,
                favorites: state.thread.favorites.value,
                choice: state.thread.model.value,
                onChanged: (next) => unawaited(state.thread.setModel(next)),
                onFavorite: (model) => unawaited(state.toggleFavorite(model)),
                permissions: permissions,
                permissionsNote: note,
                onPermissions: (next) =>
                    unawaited(state.thread.setPermissions(next)),
              ),
            ),
            if (permissions !=
                state.defaultPermissionsFor(state.startRoot.value))
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: _maxChipWidth),
                child: PermissionsMenu(
                  value: permissions,
                  note: note,
                  onChanged: (next) =>
                      unawaited(state.thread.setPermissions(next)),
                ),
              ),
          ],
        ),
      );
    },
  );
}

class StartStrip extends StatelessWidget {
  const StartStrip({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([state.agents.composing, state.startRoot]),
    builder: (context, _) => GitStatusBuilder(
      state: state,
      builder: (git) => Wrap(
        spacing: WsMetrics.space2,
        runSpacing: WsMetrics.space2,
        children: [
          RunOnMenu(state: state),
          if (!state.agents.composing.value &&
              state.startRoot.value != null &&
              git.gitThread) ...[
            WorkspaceMenu(state: state),
            if (!state.thread.builtIn)
              IssueMenu(
                key: ObjectKey(git),
                state: state,
                git: git,
                root: state.startRoot.value!,
              ),
          ],
        ],
      ),
    ),
  );
}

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
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      onTap: () => pickProject(
        context,
        state,
        choose: (chosen) => state.chooseStartRoot(chosen.root),
      ),
      child: StartChip(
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
      state.thread.newWorktree,
      state.thread.base,
      state.thread.worktree,
    ]),
    builder: (context, _) {
      final worktree = state.thread.newWorktree.value;
      final base = state.thread.base.value;
      final current = state.thread.worktree.value == null
          ? 'Current checkout'
          : 'Current worktree';
      return Wrap(
        spacing: WsMetrics.space2,
        runSpacing: WsMetrics.space2,
        children: [
          MenuButton<bool>(
            tooltip: 'Workspace',
            onSelected: (next) => state.thread.newWorktree.value = next,
            entries: (choose) => [
              MenuRow(label: current, onTap: () => choose(false)),
              MenuRow(label: 'New worktree', onTap: () => choose(true)),
            ],
            child: StartChip(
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
      refs = await state.thread.git.value.backend.refs('', limit: 200);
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
    onSelected: (name) => widget.state.thread.base.value = name,
    entries: (choose) => [
      for (final ref in _refs?.refs ?? const [])
        MenuRow(label: ref.shown, onTap: () => choose(ref.name)),
    ],
    trigger: (open) => InkWell(
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      onTap: () => unawaited(_load(open)),
      child: StartChip(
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
    required this.favorites,
    required this.choice,
    required this.onChanged,
    required this.onFavorite,
    this.permissions,
    this.permissionsNote,
    this.onPermissions,
  });

  final List<BridgeProvider> providers;
  final List<BridgeModelFavorite> favorites;
  final BridgeModelChoice? choice;
  final ValueChanged<BridgeModelChoice> onChanged;
  final ValueChanged<BridgeModelFavorite> onFavorite;
  final BridgePermissions? permissions;
  final String? permissionsNote;
  final ValueChanged<BridgePermissions>? onPermissions;

  @override
  Widget build(BuildContext context) {
    final current = choice;
    final model = current == null ? null : modelOf(providers, current);
    final mode = permissions;
    final onMode = onPermissions;
    final footer = [
      if (current != null && model != null)
        for (final option in model.options)
          _EffortMenu(option: option, choice: current, onChanged: onChanged),
      if (mode != null && onMode != null)
        PermissionsMenu(
          value: mode,
          note: permissionsNote,
          onChanged: onMode,
          group: modelPickerGroup,
        ),
    ];
    return ModelPicker(
      providers: providers,
      favorites: favorites,
      onChanged: onChanged,
      onFavorite: onFavorite,
      footer: footer.isEmpty
          ? null
          : Wrap(
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: footer,
            ),
      child: StartChip(
        icon: LucideIcons.sparkles,
        label: _modelLabel(current, model),
        menu: true,
      ),
    );
  }
}

String _modelLabel(BridgeModelChoice? choice, BridgeModel? model) {
  if (model == null) return choice?.model ?? 'Choose model';
  for (final option in model.options) {
    if (option.id != 'effort' || choice == null) continue;
    final picked = _pickedIndex(option, choice);
    if (picked >= 0) return '${model.name} · ${option.labels[picked]}';
  }
  return model.name;
}

int _pickedIndex(BridgeModelOption option, BridgeModelChoice choice) {
  final at = choice.optionIds.indexOf(option.id);
  final value = at < 0 ? option.default_ : choice.values[at];
  return option.choices.indexOf(value ?? '');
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
    final picked = _pickedIndex(option, choice);
    return MenuButton<String>(
      tooltip: option.label,
      group: modelPickerGroup,
      onSelected: (id) => onChanged(_withValue(choice, option.id, id)),
      entries: (choose) => [
        for (final (index, id) in option.choices.indexed)
          MenuRow(label: option.labels[index], onTap: () => choose(id)),
      ],
      child: StartChip(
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
    this.note,
    this.group,
  });

  final BridgePermissions value;
  final ValueChanged<BridgePermissions> onChanged;
  final String? note;
  final Object? group;

  @override
  Widget build(BuildContext context) {
    return MenuButton<BridgePermissions>(
      tooltip: 'Permissions',
      group: group,
      onSelected: onChanged,
      width: 280,
      entries: (choose) => [
        if (note case final note?) MenuHeading(note),
        for (final mode in BridgePermissions.values)
          MenuRow(
            label: permissionsText(mode).$1,
            detail: permissionsText(mode).$2,
            onTap: () => choose(mode),
          ),
      ],
      child: StartChip(
        icon: LucideIcons.shield,
        label: permissionsText(value).$1,
        menu: true,
      ),
    );
  }
}

class StartChip extends StatelessWidget {
  const StartChip({
    super.key,
    required this.icon,
    required this.label,
    this.menu = false,
    this.trailing,
  });

  final IconData icon;
  final String label;
  final bool menu;
  final IconData? trailing;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 28,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border.all(color: ws.borderStrong),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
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
          if (trailing ?? (menu ? LucideIcons.chevronDown : null)
              case final end?) ...[
            const SizedBox(width: WsMetrics.space1),
            Icon(end, size: 13, color: ws.textFaint),
          ],
        ],
      ),
    );
  }
}
