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
import 'model_options.dart';
import 'model_picker.dart';
import 'project_picker.dart';
import 'provider_mark.dart';
import 'set_picker.dart';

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

class ComposerChips extends StatelessWidget {
  const ComposerChips({super.key, required this.state});

  static const _roomForPermissionsLabel = 340.0;

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.thread.model,
      state.thread.providers,
      state.thread.favorites,
      state.thread.permissions,
      state.thread.status,
      state.thread.items,
      state.thread.tools,
    ]),
    builder: (context, _) {
      final permissions = state.thread.permissions.value;
      final note = _permissionsNote(state);
      final root = state.thread.root;
      final usual = state.defaultPermissionsFor(
        root == null || state.isNoProjectRoot(root) ? null : root,
      );
      return LayoutBuilder(
        builder: (context, room) => Row(
          mainAxisAlignment: MainAxisAlignment.end,
          spacing: 2,
          children: [
            Flexible(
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
                docked: true,
              ),
            ),
            if (state.thread.tools.sets != null)
              SetPicker(
                state: state,
                thread: state.thread,
                iconOnly: room.maxWidth < _roomForPermissionsLabel,
                maxWidth: room.maxWidth / 2,
              ),
            if (state.thread.items.value.isNotEmpty && permissions != usual)
              PermissionsMenu(
                value: permissions,
                note: note,
                iconOnly: room.maxWidth < _roomForPermissionsLabel,
                onChanged: (next) =>
                    unawaited(state.thread.setPermissions(next)),
              ),
          ],
        ),
      );
    },
  );
}

String? _permissionsNote(SessionState state) =>
    state.thread.status.value == RunStatus.idle
    ? null
    : 'Applies from your next message. '
          'Some providers need the turn stopped first.';

class StartStrip extends StatelessWidget {
  const StartStrip({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.agents.composing,
      state.startRoot,
      state.thread.permissions,
      state.thread.status,
    ]),
    builder: (context, _) => GitStatusBuilder(
      state: state,
      builder: (git) => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Expanded(
            child: Wrap(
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
          PermissionsMenu(
            value: state.thread.permissions.value,
            note: _permissionsNote(state),
            onChanged: (next) => unawaited(state.thread.setPermissions(next)),
          ),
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
        child: SizedBox(
          height: WsMetrics.sizeButton,
          child: Center(
            widthFactor: 1,
            child: Text(
              'Run on ${state.hostNameOf(state.startAddress)}',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: context.ws.textMuted,
              ),
            ),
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
    this.docked = false,
  });

  final bool docked;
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
    return ModelPicker(
      docked: docked,
      providers: providers,
      favorites: favorites,
      choice: current,
      onChanged: onChanged,
      onFavorite: onFavorite,
      permissions: mode == null || onMode == null
          ? null
          : PermissionsMenu(
              value: mode,
              note: permissionsNote,
              onChanged: onMode,
              group: modelPickerGroup,
            ),
      child: StartChip(
        icon: LucideIcons.bot,
        bare: docked,
        leading: switch (providers
            .where((provider) => provider.instance == current?.instance)
            .firstOrNull) {
          final provider? => ProviderMark(
            instance: provider.instance,
            name: provider.name,
          ),
          null => null,
        },
        label: model?.chipName ?? current?.model ?? 'Choose model',
        suffix: current == null || model == null
            ? null
            : ModelTraitsLabel(model: model, choice: current),
        menu: true,
      ),
    );
  }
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

IconData _permissionsIcon(BridgePermissions mode) => switch (mode) {
  BridgePermissions.supervised => LucideIcons.lock,
  BridgePermissions.autoAcceptEdits => LucideIcons.pencilLine,
  BridgePermissions.auto => LucideIcons.shieldCheck,
  BridgePermissions.fullAccess => LucideIcons.shieldOff,
};

class PermissionsMenu extends StatelessWidget {
  const PermissionsMenu({
    super.key,
    required this.value,
    required this.onChanged,
    this.note,
    this.group,
    this.iconOnly = false,
  });

  final BridgePermissions value;
  final ValueChanged<BridgePermissions> onChanged;
  final String? note;
  final Object? group;
  final bool iconOnly;

  @override
  Widget build(BuildContext context) {
    final (name, description) = permissionsText(value);
    return MenuButton<BridgePermissions>(
      group: group,
      above: true,
      end: true,
      fromChecked: true,
      onSelected: onChanged,
      width: 280,
      entries: (choose) => [
        if (note case final note?) MenuHeading(note),
        for (final mode in BridgePermissions.values)
          MenuRow(
            label: permissionsText(mode).$1,
            description: permissionsText(mode).$2,
            icon: _permissionsIcon(mode),
            wrap: true,
            checked: mode == value,
            onTap: () => choose(mode),
          ),
      ],
      trigger: (open) => Tooltip(
        message: 'Permissions: $name. $description',
        child: InkWell(
          key: const Key('permissions'),
          borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
          focusColor: context.ws.glassHighlightRim,
          onTap: open,
          child: StartChip(
            icon: _permissionsIcon(value),
            label: name,
            iconOnly: iconOnly,
            bare: true,
            menu: true,
          ),
        ),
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
    this.bare = false,
    this.iconOnly = false,
    this.trailing,
    this.leading,
    this.suffix,
  });

  final IconData icon;
  final Widget? leading;
  final Widget? suffix;
  final String label;
  final bool menu;
  final bool bare;
  final bool iconOnly;
  final IconData? trailing;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final gap = bare ? WsMetrics.space2 : WsMetrics.space1;
    final end = trailing ?? (menu ? LucideIcons.chevronDown : null);
    return Container(
      height: WsMetrics.sizeButton,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: bare
          ? null
          : BoxDecoration(
              border: Border.all(color: ws.borderStrong),
              borderRadius: BorderRadius.circular(WsMetrics.radius),
            ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: gap,
        children: [
          leading ??
              Icon(
                icon,
                size: bare ? WsMetrics.iconMd : 13,
                color: ws.textMuted,
              ),
          if (!iconOnly)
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
          ?suffix,
          if (end != null)
            Icon(end, size: bare ? WsMetrics.iconSm : 13, color: ws.textFaint),
        ],
      ),
    );
  }
}
