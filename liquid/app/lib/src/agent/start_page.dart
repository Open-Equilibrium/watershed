import 'dart:async';
import 'dart:math' as math;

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
import 'provider_mark.dart';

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
                upward: true,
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
    this.upward = false,
  });

  final bool upward;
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
    final effort = current == null
        ? null
        : model?.options.where((option) => option.id == 'effort').firstOrNull;
    final footer = [
      if (current != null && model != null)
        for (final option in model.options)
          if (option != effort)
            _OptionSegments(
              option: option,
              choice: current,
              onChanged: onChanged,
            ),
      if (mode != null && onMode != null)
        PermissionsMenu(
          value: mode,
          note: permissionsNote,
          onChanged: onMode,
          group: modelPickerGroup,
        ),
    ];
    return ModelPicker(
      upward: upward,
      providers: providers,
      favorites: favorites,
      onChanged: onChanged,
      onFavorite: onFavorite,
      current: current?.instance,
      effort: current == null || model == null || effort == null
          ? null
          : _EffortColumn(
              option: effort,
              choice: current,
              model: model.name,
              onChanged: onChanged,
            ),
      footer: footer.isEmpty
          ? null
          : Row(spacing: WsMetrics.space3, children: footer),
      child: StartChip(
        icon: LucideIcons.bot,
        leading: switch (providers
            .where((provider) => provider.instance == current?.instance)
            .firstOrNull) {
          final provider? => ProviderMark(
            instance: provider.instance,
            name: provider.name,
            size: 14,
          ),
          null => null,
        },
        label: model?.name ?? current?.model ?? 'Choose model',
        suffix: current == null || model == null
            ? null
            : _effortSuffix(context, model, current),
        menu: true,
      ),
    );
  }
}

const _specialEfforts = {'ultracode', 'max', 'default', 'ultra'};
const _offEfforts = {'off', 'none'};
const _mostEffortBars = 7;

Widget? _effortSuffix(
  BuildContext context,
  BridgeModel model,
  BridgeModelChoice choice,
) {
  final ws = context.ws;
  final effort = model.options.where((o) => o.id == 'effort').firstOrNull;
  final speed = model.options.where((o) => o.id == 'serviceTier').firstOrNull;
  final speedLabel = switch (speed) {
    null => null,
    final option => switch (_pickedIndex(option, choice)) {
      < 0 => null,
      final index => option.labels[index],
    },
  };
  final fast = speedLabel == 'Fast' || speedLabel == 'Ultrafast';
  final level = effort == null ? null : _effortLevel(effort, choice);
  final parts = [
    switch (level) {
      (special: final String label, count: _, filled: _) => Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact),
      ),
      (special: null, :final count, :final filled) => EffortGlyph(
        count: count,
        filled: filled,
      ),
      null => null,
    },
    if (fast)
      Icon(
        LucideIcons.zap,
        size: 12,
        color: ws.textMuted,
        semanticLabel: speedLabel,
      ),
  ].nonNulls.toList();
  if (parts.isEmpty) return null;
  return Row(
    mainAxisSize: MainAxisSize.min,
    spacing: WsMetrics.space2,
    children: parts,
  );
}

({String? special, int count, int filled})? _effortLevel(
  BridgeModelOption option,
  BridgeModelChoice choice,
) {
  final picked = _pickedIndex(option, choice);
  if (picked < 0) return null;
  final value = option.choices[picked];
  if (_specialEfforts.contains(value)) {
    return (special: option.labels[picked], count: 0, filled: 0);
  }
  var levels = [
    for (final choice in option.choices)
      if (!_specialEfforts.contains(choice)) choice,
  ];
  if (levels.length < 2 || levels.length > _mostEffortBars) {
    return (special: option.labels[picked], count: 0, filled: 0);
  }
  if (_offEfforts.contains(levels.last)) levels = levels.reversed.toList();
  final off = _offEfforts.contains(levels.first);
  final at = levels.indexOf(value);
  return (
    special: null,
    count: off ? levels.length - 1 : levels.length,
    filled: off ? at : at + 1,
  );
}

class EffortGlyph extends StatelessWidget {
  const EffortGlyph({super.key, required this.count, required this.filled});

  static const _height = 14.0;

  final int count;
  final int filled;

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: Size(4.0 * count - 2, _height),
    painter: _EffortBars(count, filled, context.ws.textMuted),
  );
}

class _EffortBars extends CustomPainter {
  const _EffortBars(this.count, this.filled, this.color);

  final int count;
  final int filled;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final tallest = size.height - 2;
    final step = math.max(1, (tallest / 2 / math.max(count - 1, 1)).round());
    for (var index = 0; index < count; index++) {
      final height = tallest - (count - 1 - index) * step;
      canvas.drawRect(
        Rect.fromLTWH(index * 4.0, tallest - height, 2, height),
        Paint()..color = color.withValues(alpha: index < filled ? 1 : 0.4),
      );
    }
  }

  @override
  bool shouldRepaint(_EffortBars old) =>
      old.count != count || old.filled != filled || old.color != color;
}

int _pickedIndex(BridgeModelOption option, BridgeModelChoice choice) {
  final at = choice.optionIds.indexOf(option.id);
  final value = at < 0 ? option.default_ : choice.values[at];
  return option.choices.indexOf(value ?? '');
}

class _EffortColumn extends StatelessWidget {
  const _EffortColumn({
    required this.option,
    required this.choice,
    required this.model,
    required this.onChanged,
  });

  final BridgeModelOption option;
  final BridgeModelChoice choice;
  final String model;
  final ValueChanged<BridgeModelChoice> onChanged;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final picked = _pickedIndex(option, choice);
    final muted = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: 40,
          margin: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: ws.border)),
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Text(option.label, style: muted),
              Expanded(
                child: Text(
                  model,
                  textAlign: TextAlign.end,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: muted.copyWith(fontSize: WsMetrics.fsSmall),
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: ListView(
            padding: const EdgeInsets.all(WsMetrics.space2),
            children: [
              for (final (index, id) in option.choices.indexed)
                InkWell(
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                  onTap: () => onChanged(_withValue(choice, option.id, id)),
                  child: Container(
                    height: 32,
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            option.labels[index],
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: ws.text,
                              fontSize: WsMetrics.fsCompact,
                            ),
                          ),
                        ),
                        if (index == picked)
                          Icon(
                            LucideIcons.check,
                            size: WsMetrics.iconMd,
                            color: ws.accent,
                          ),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _OptionSegments extends StatelessWidget {
  const _OptionSegments({
    required this.option,
    required this.choice,
    required this.onChanged,
  });

  final BridgeModelOption option;
  final BridgeModelChoice choice;
  final ValueChanged<BridgeModelChoice> onChanged;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final picked = _pickedIndex(option, choice);
    final small = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall);
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space2,
      children: [
        Text(option.label, style: small),
        Container(
          decoration: BoxDecoration(
            border: Border.all(color: ws.border),
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final (index, id) in option.choices.indexed)
                InkWell(
                  onTap: () => onChanged(_withValue(choice, option.id, id)),
                  child: Container(
                    height: 24,
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    alignment: Alignment.center,
                    color: index == picked ? ws.hover : null,
                    child: Text(
                      option.labels[index],
                      style: small.copyWith(
                        color: index == picked ? ws.text : ws.textMuted,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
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
    this.leading,
    this.suffix,
  });

  final IconData icon;
  final Widget? leading;
  final Widget? suffix;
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
          leading ?? Icon(icon, size: 13, color: ws.textMuted),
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
          if (suffix case final suffix?) ...[
            const SizedBox(width: WsMetrics.space2),
            suffix,
          ],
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
