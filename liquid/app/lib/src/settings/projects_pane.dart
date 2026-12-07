import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/handoff.dart';
import '../rust/api/project_settings.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's icons for actions, with the labels the segments show.
const _actionIcons = [
  ('play', 'Play'),
  ('test', 'Test'),
  ('lint', 'Lint'),
  ('configure', 'Configure'),
  ('build', 'Build'),
  ('debug', 'Debug'),
];

/// T3 Code's Projects page: each project's actions, its t3.json actions to import, and automatic
/// pull, saved to T3 Code's settings for that project (ADR-0350).
class ProjectsPane extends StatefulWidget {
  const ProjectsPane({super.key, required this.host});

  final HostBackend host;

  @override
  State<ProjectsPane> createState() => _ProjectsPaneState();
}

class _ProjectsPaneState extends State<ProjectsPane> {
  List<BridgeHostProject>? _projects;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final projects = await widget.host.hostProjects();
      if (mounted) setState(() => _projects = projects);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not read the projects: $error');
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final projects = _projects;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space6,
        WsMetrics.space5,
        WsMetrics.space6,
        WsMetrics.space5,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Projects',
            style: Theme.of(context).textTheme.titleMedium
                ?.copyWith(fontWeight: WsMetrics.fwSemibold),
          ),
          const SizedBox(height: WsMetrics.space5),
          if (projects == null) ...[
            if (_problem == null) const LoadingRow(),
          ] else if (projects.isEmpty)
            Text(
              'No projects yet',
              style: TextStyle(color: context.ws.textMuted),
            )
          else
            for (final project in projects)
              Padding(
                padding: const EdgeInsets.only(bottom: WsMetrics.space6),
                child: _ProjectSettings(
                  key: ValueKey(project.root),
                  host: widget.host,
                  project: project,
                ),
              ),
          if (_problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      ),
    );
  }
}

class _ProjectSettings extends StatefulWidget {
  const _ProjectSettings({
    super.key,
    required this.host,
    required this.project,
  });

  final HostBackend host;
  final BridgeHostProject project;

  @override
  State<_ProjectSettings> createState() => _ProjectSettingsState();
}

class _ProjectSettingsState extends State<_ProjectSettings> {
  BridgeProjectSettings? _settings;
  String? _problem;
  int _generation = 0;
  Future<void> _saves = Future.value();

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final settings = await widget.host.projectSettings(widget.project.root);
      if (mounted) setState(() => _settings = settings);
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _problem =
              'Could not read the settings of ${widget.project.title}: $error',
        );
      }
    }
  }

  /// Shows [patch] at once and saves it in order; a save that fails shows a notice and reads the
  /// project's settings again, unless a later change has superseded it.
  void _save(BridgeProjectSettings current, BridgeProjectSettingsPatch patch) {
    final generation = ++_generation;
    setState(() {
      _settings = BridgeProjectSettings(
        actions: patch.actions ?? current.actions,
        autoPull: patch.autoPull ?? current.autoPull,
        file: current.file,
      );
      _problem = null;
    });
    final save = _saves.then(
      (_) => widget.host.updateProjectSettings(widget.project.root, patch),
    );
    _saves = save.catchError((_) {});
    unawaited(
      save.catchError((Object error) {
        if (!mounted || generation != _generation) return;
        setState(
          () => _problem =
              'Could not save the settings of ${widget.project.title}: $error',
        );
        unawaited(_read());
      }),
    );
  }

  Future<void> _edit(
    BridgeProjectSettings current,
    BridgeProjectAction? original,
  ) async {
    final result = await showDialog<_ActionEdit>(
      context: context,
      builder: (_) => _ActionDialog(original: original),
    );
    if (result == null || !mounted) return;
    final actions = [...current.actions];
    if (result.delete) {
      actions.removeWhere((action) => action.id == original?.id);
    } else if (result.action case final action?) {
      final index = actions.indexWhere((listed) => listed.id == original?.id);
      if (index < 0) {
        actions.add(action);
      } else {
        actions[index] = action;
      }
    }
    _save(current, BridgeProjectSettingsPatch(actions: actions));
  }

  Future<void> _import(BridgeProjectSettings current) async {
    final picked = await showDialog<BridgeProjectAction>(
      context: context,
      builder: (_) => _ImportDialog(actions: _importable(current)),
    );
    if (picked == null || !mounted) return;
    _save(
      current,
      BridgeProjectSettingsPatch(actions: [...current.actions, picked]),
    );
  }

  /// The actions of t3.json that no action of the project already has, by command or name.
  List<BridgeProjectAction> _importable(BridgeProjectSettings current) => [
    for (final action in current.file.actions)
      if (!current.actions.any(
        (listed) =>
            listed.command == action.command ||
            listed.name.toLowerCase() == action.name.toLowerCase(),
      ))
        action,
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final settings = _settings;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          widget.project.title,
          style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
        ),
        Text(
          widget.project.root,
          style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
        ),
        const SizedBox(height: WsMetrics.space5),
        if (settings == null) ...[
          if (_problem == null) const LoadingRow(),
        ] else ...[
          SettingRow.text(
            actionsText,
            control: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (_importable(settings).isNotEmpty)
                  SecondaryButton(
                    label: 'Import scripts',
                    onPressed: () => unawaited(_import(settings)),
                  ),
                const SizedBox(width: WsMetrics.space3),
                PrimaryButton(
                  label: 'Add action',
                  onPressed: () => unawaited(_edit(settings, null)),
                ),
              ],
            ),
          ),
          for (final action in settings.actions)
            _ActionRow(
              action: action,
              onEdit: () => unawaited(_edit(settings, action)),
            ),
          if (settings.file.status == BridgeProjectFileStatus.invalid)
            SettingRow.text(t3JsonIsInvalidText),
          SettingRow.text(
            automaticallyPullText,
            control: SettingSwitch(
              key: Key('automatic-pull ${widget.project.root}'),
              value: settings.autoPull,
              onChanged: (on) =>
                  _save(settings, BridgeProjectSettingsPatch(autoPull: on)),
            ),
          ),
        ],
        if (_problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }
}

/// The style of a command: monospace, as T3 Code shows commands.
TextStyle _mono(Color color) => TextStyle(
  fontFamily: WsMetrics.fontMono.first,
  fontFamilyFallback: WsMetrics.fontMono,
  color: color,
  fontSize: WsMetrics.fsSmall,
);

/// One of a project's actions, with its command in monospace and a button to edit it.
class _ActionRow extends StatelessWidget {
  const _ActionRow({required this.action, required this.onEdit});

  final BridgeProjectAction action;
  final VoidCallback onEdit;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(action.name),
              Text(action.command, style: _mono(context.ws.textMuted)),
            ],
          ),
        ),
        LiquidIconButton(
          icon: LucideIcons.pencil,
          tooltip: 'Edit ${action.name}',
          onPressed: onEdit,
        ),
      ],
    ),
  );
}

/// What the editor returns: the saved action, or [delete].
typedef _ActionEdit = ({bool delete, BridgeProjectAction? action});

/// T3 Code's Add Action and Edit Action dialog. Preview settings are kept as they are, since
/// Liquid has no preview yet.
class _ActionDialog extends StatefulWidget {
  const _ActionDialog({required this.original});

  final BridgeProjectAction? original;

  @override
  State<_ActionDialog> createState() => _ActionDialogState();
}

class _ActionDialogState extends State<_ActionDialog> {
  late final _name = TextEditingController(text: widget.original?.name);
  late final _command = TextEditingController(text: widget.original?.command);
  late String _icon = widget.original?.icon ?? 'play';
  late bool _onCreate = widget.original?.runOnWorktreeCreate ?? false;
  late bool _wait = widget.original?.waitForSetup ?? false;
  late bool _onSettle = widget.original?.runOnSettle ?? false;
  late bool _stopOnSettle = widget.original?.stopOnSettle ?? false;
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    _command.dispose();
    super.dispose();
  }

  void _save() {
    final name = _name.text.trim();
    final command = _command.text.trim();
    if (name.isEmpty) {
      setState(() => _problem = 'Name is required.');
      return;
    }
    if (command.isEmpty) {
      setState(() => _problem = 'Command is required.');
      return;
    }
    final original = widget.original;
    Navigator.of(context).pop((
      delete: false,
      action: BridgeProjectAction(
        id: original?.id ?? '',
        name: name,
        command: command,
        icon: _icon,
        runOnWorktreeCreate: _onCreate,
        waitForSetup: _onCreate && _wait,
        runOnSettle: _onSettle,
        stopOnSettle: _stopOnSettle,
        previewUrl: original?.previewUrl,
        autoOpenPreview: original?.autoOpenPreview ?? false,
      ),
    ));
  }

  Widget _switch(String label, bool value, ValueChanged<bool>? onChanged) =>
      Row(
        children: [
          Expanded(child: Text(label)),
          SettingSwitch(value: value, onChanged: onChanged),
        ],
      );

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.original == null ? 'Add Action' : 'Edit Action',
    actions: [
      SecondaryButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
      if (widget.original != null)
        DangerButton(
          label: 'Delete action',
          onPressed: () =>
              Navigator.of(context).pop((delete: true, action: null)),
        ),
      PrimaryButton(label: 'Save action', onPressed: _save),
    ],
    children: [
      TextField(
        key: const Key('action-name'),
        controller: _name,
        autofocus: true,
        decoration: const InputDecoration(hintText: 'Name', isDense: true),
      ),
      Segments<String>(
        dense: true,
        options: _actionIcons,
        selected: _icon,
        onSelect: (icon) => setState(() => _icon = icon),
      ),
      TextField(
        key: const Key('action-command'),
        controller: _command,
        decoration: const InputDecoration(hintText: 'Command', isDense: true),
      ),
      _switch(
        'Run automatically on worktree creation',
        _onCreate,
        (on) => setState(() => _onCreate = on),
      ),
      if (_onCreate)
        _switch(
          'Wait for it to finish before the agent starts',
          _wait,
          (on) => setState(() => _wait = on),
        ),
      _switch(
        "Run in the thread's worktree when the thread settles",
        _onSettle,
        (on) => setState(() => _onSettle = on),
      ),
      _switch(
        'Stop this action when the thread settles',
        _stopOnSettle,
        (on) => setState(() => _stopOnSettle = on),
      ),
      if (_problem case final problem?)
        Text(
          problem,
          style: TextStyle(
            color: context.ws.danger,
            fontSize: WsMetrics.fsSmall,
          ),
        ),
    ],
  );
}

/// The actions of a checkout's t3.json that the project does not have yet; a pick imports one.
class _ImportDialog extends StatelessWidget {
  const _ImportDialog({required this.actions});

  final List<BridgeProjectAction> actions;

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Import from t3.json',
    actions: [
      SecondaryButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
    ],
    children: [
      Text(
        'Add actions declared by this checkout without editing them first.',
        style: TextStyle(color: context.ws.textMuted),
      ),
      for (final action in actions)
        InkWell(
          onTap: () => Navigator.of(context).pop(action),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(action.name),
                Text(action.command, style: _mono(context.ws.textMuted)),
              ],
            ),
          ),
        ),
    ],
  );
}

const actionsText = SettingText(
  'Actions',
  "Commands that run in this project's checkout or its worktree.",
);
const t3JsonIsInvalidText = SettingText(
  't3.json is invalid',
  'A t3.json exists in this checkout but fails to parse, so every action and icon it declares is ignored. Check the JSON syntax and icon values.',
);
const automaticallyPullText = SettingText(
  'Automatically pull',
  "Keeps this project's default branch current when the checkout has no local changes or commits.",
);

/// The settings of this page that the Settings search finds.
const projectsTexts = [actionsText, t3JsonIsInvalidText, automaticallyPullText];
