import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/git.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'git_actions.dart';
import 'input_lane.dart';
import 'issue_picker.dart';
import 'model_picker.dart';
import 'permissions_menu.dart';
import 'project_picker.dart';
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
  const ComposerChips({super.key, required this.state, this.models});

  static const _roomForPermissionsLabel = 340.0;

  final SessionState state;
  final GlobalKey<ModelMenuState>? models;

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
      final thread = state.thread;
      final permissions = thread.permissions.value;
      final note = _permissionsNote(state);
      final root = thread.root;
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
                key: models,
                providers: thread.providers.value,
                favorites: thread.favorites.value,
                choice: thread.model.value,
                onChanged: (next) => unawaited(thread.setModel(next)),
                onFavorite: (model) => unawaited(thread.toggleFavorite(model)),
                permissions: permissions,
                permissionsNote: note,
                onPermissions: (next) => unawaited(thread.setPermissions(next)),
                docked: true,
              ),
            ),
            if (thread.tools.sets != null)
              SetPicker(
                state: state,
                thread: thread,
                iconOnly: room.maxWidth < _roomForPermissionsLabel,
                maxWidth: room.maxWidth / 2,
              ),
            if (thread.items.value.isNotEmpty && permissions != usual)
              PermissionsMenu(
                value: permissions,
                note: note,
                iconOnly: room.maxWidth < _roomForPermissionsLabel,
                onChanged: (next) => unawaited(thread.setPermissions(next)),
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
  Widget build(BuildContext context) {
    final thread = state.thread;
    return ListenableBuilder(
      listenable: Listenable.merge([
        state.agents.composing,
        state.startRoot,
        thread.permissions,
        thread.status,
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
                    if (!thread.builtIn)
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
              value: thread.permissions.value,
              note: _permissionsNote(state),
              onChanged: (next) => unawaited(thread.setPermissions(next)),
            ),
          ],
        ),
      ),
    );
  }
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
              'Run on ${state.hostNameOf(state.startHostAddress)}',
              style: smallStyle(context.ws.textMuted),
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
      onTap: () {
        final draft = state.thread;
        pickProject(
          context,
          state,
          choose: (chosen) => state.chooseStartRoot(
            chosen.root,
            of: draft,
            environment: chosen.environment,
          ),
        );
      },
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
