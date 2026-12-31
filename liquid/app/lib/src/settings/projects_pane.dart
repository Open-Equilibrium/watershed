import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
import '../dialog_form.dart';
import '../rust/api/project_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../setting_text.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'github_accounts_section.dart';
import 'host_settings_pane.dart';
import 'setting_list.dart';

const _actionIcons = [
  ('play', 'Play'),
  ('test', 'Test'),
  ('lint', 'Lint'),
  ('configure', 'Configure'),
  ('build', 'Build'),
  ('debug', 'Debug'),
];

class const ProjectsPane({super.key, required super.host}) extends HostPane {
  @override
  State<ProjectsPane> createState() => _ProjectsPaneState();
}

class _ProjectsPaneState() extends HostPaneState<ProjectsPane> {
  late final _projects = hold(
    'projects',
    () => widget.host.hostProjects(),
    quiet: true,
  );

  @override
  Widget build(BuildContext context) => SettingsPane(
    title: 'Projects',
    children: _projects.rows(
      (projects) => [
        if (projects.isEmpty)
          Text('No projects yet', style: TextStyle(color: context.ws.textMuted))
        else
          ProjectAccounts(
            host: widget.host,
            builder: (context, accountOf) => Column(
              crossAxisAlignment: .start,
              children: [
                for (final project in projects)
                  Padding(
                    key: ValueKey(project.root),
                    padding: const .only(bottom: WsMetrics.space6),
                    child: _ProjectSettings(
                      host: widget.host,
                      project: project,
                      account: accountOf(project.root),
                    ),
                  ),
              ],
            ),
          ),
      ],
    ),
  );
}

class const _ProjectSettings({
  required super.host,
  required final HostProject project,
  required final Widget? account,
}) extends HostPane {
  @override
  State<_ProjectSettings> createState() => _ProjectSettingsState();
}

class _ProjectSettingsState() extends HostPaneState<_ProjectSettings> {
  late final _settings = hold(
    'settings of ${widget.project.title}',
    () => widget.host.projectSettings(widget.project.root),
    quiet: true,
  );

  void _save(BridgeProjectSettings current, BridgeProjectSettingsPatch patch) {
    final root = widget.project.root;
    unawaited(
      _settings.change(
        .new(
          actions: patch.actions ?? current.actions,
          autoPull: patch.autoPull ?? current.autoPull,
          file: current.file,
        ),
        () => queue((host) => host.updateProjectSettings(root, patch)),
      ),
    );
  }

  Future<void> _edit(
    BridgeProjectSettings current,
    ProjectScriptConfig? original,
  ) async {
    final result = await _askAction(context, original);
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
    final picked = await showDialog<ProjectScriptConfig>(
      context: context,
      builder: (_) => _ImportDialog(actions: _importable(current)),
    );
    if (picked == null || !mounted) return;
    _save(
      current,
      BridgeProjectSettingsPatch(actions: [...current.actions, picked]),
    );
  }

  List<ProjectScriptConfig> _importable(BridgeProjectSettings current) => [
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
    return Column(
      crossAxisAlignment: .start,
      children: [
        Text(
          widget.project.title,
          style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
        ),
        Text(widget.project.root, style: smallStyle(ws.textMuted)),
        const SizedBox(height: WsMetrics.space5),
        ..._settings.rows(_rows),
      ],
    );
  }

  List<Widget> _rows(BridgeProjectSettings settings) => [
    SettingRow.text(
      actionsText,
      control: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          if (_importable(settings).isNotEmpty)
            SecondaryButton(
              label: 'Import scripts',
              onPressed: () => unawaited(_import(settings)),
            ),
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
    if (settings.file.status == .invalid) SettingRow.text(t3JsonIsInvalidText),
    _projectSettings(widget.project.root).column(
      settings,
      const .new(
        actions: [],
        autoPull: false,
        file: .new(status: .missing, actions: []),
      ),
      (patch) => _save(settings, patch),
    ),
    ?widget.account,
  ];
}

Widget _actionText(BuildContext context, ProjectScriptConfig action) => Column(
  crossAxisAlignment: .start,
  children: [
    Text(action.name),
    Text(action.command, style: smallStyle(context.ws.textMuted).mono),
  ],
);

class const _ActionRow({
  required final ProjectScriptConfig action,
  required final VoidCallback onEdit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(bottom: WsMetrics.space3),
    child: Row(
      children: [
        Expanded(child: _actionText(context, action)),
        LiquidIconButton(
          icon: LucideIcons.pencil,
          tooltip: 'Edit ${action.name}',
          onPressed: onEdit,
        ),
      ],
    ),
  );
}

typedef _ActionEdit = ({bool delete, ProjectScriptConfig? action});

Future<_ActionEdit?> _askAction(
  BuildContext context,
  ProjectScriptConfig? original,
) {
  final name = TextEditingController(text: original?.name);
  final command = TextEditingController(text: original?.command);
  var icon = original?.icon ?? 'play';
  var onCreate = original?.runOnWorktreeCreate ?? false;
  var wait = original?.waitForSetup ?? false;
  var onSettle = original?.runOnSettle ?? false;
  var stopOnSettle = original?.stopOnSettle ?? false;
  return askForm(
    context,
    FormDialog(
      title: original == null ? 'Add Action' : 'Edit Action',
      action: 'Save action',
      fields: [name, command],
      wrong: () => name.text.trim().isEmpty
          ? 'Name is required.'
          : command.text.trim().isEmpty
          ? 'Command is required.'
          : null,
      send: () async => (
        delete: false,
        action: ProjectScriptConfig(
          id: original?.id ?? '',
          name: name.text.trim(),
          command: command.text.trim(),
          icon: icon,
          runOnWorktreeCreate: onCreate,
          waitForSetup: onCreate && wait,
          runOnSettle: onSettle,
          stopOnSettle: stopOnSettle,
          previewUrl: original?.previewUrl,
          autoOpenPreview: original?.autoOpenPreview ?? false,
        ),
      ),
      others: (context) => [
        if (original != null)
          DangerButton(
            label: 'Delete action',
            onPressed: () =>
                Navigator.of(context).pop((delete: true, action: null)),
          ),
      ],
      children: (_, form) {
        Widget toggle(String label, bool value, ValueChanged<bool> set) => Row(
          children: [
            Expanded(child: Text(label)),
            SettingSwitch(
              value: value,
              onChanged: (on) {
                set(on);
                form.changed();
              },
            ),
          ],
        );
        return [
          WithoutKeys(
            builder: (keys) => TextField(
              inputFormatters: [keys],
              contextMenuBuilder: keys.menu,
              key: const Key('action-name'),
              controller: name,
              autofocus: true,
              decoration: const InputDecoration(
                hintText: 'Name',
                isDense: true,
              ),
            ),
          ),
          Segments<String>(
            dense: true,
            options: _actionIcons,
            selected: icon,
            onSelect: (chosen) {
              icon = chosen;
              form.changed();
            },
          ),
          WithoutKeys(
            builder: (keys) => TextField(
              key: const Key('action-command'),
              controller: command,
              inputFormatters: [keys],
              contextMenuBuilder: keys.menu,
              decoration: const InputDecoration(
                hintText: 'Command',
                isDense: true,
              ),
            ),
          ),
          toggle(
            'Run automatically on worktree creation',
            onCreate,
            (on) => onCreate = on,
          ),
          if (onCreate)
            toggle(
              'Wait for it to finish before the agent starts',
              wait,
              (on) => wait = on,
            ),
          toggle(
            "Run in the thread's worktree when the thread settles",
            onSettle,
            (on) => onSettle = on,
          ),
          toggle(
            'Stop this action when the thread settles',
            stopOnSettle,
            (on) => stopOnSettle = on,
          ),
        ];
      },
    ),
  );
}

class const _ImportDialog({required final List<ProjectScriptConfig> actions})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Import from t3.json',
    actions: const [],
    dismiss: 'Cancel',
    children: [
      Text(
        'Add actions declared by this checkout without editing them first.',
        style: TextStyle(color: context.ws.textMuted),
      ),
      for (final action in actions)
        InkButton(
          onTap: () => Navigator.of(context).pop(action),
          child: Padding(
            padding: const .symmetric(vertical: WsMetrics.space2),
            child: _actionText(context, action),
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
List<SettingGroup<BridgeProjectSettings, BridgeProjectSettingsPatch>>
_projectSettings(String root) => [
  .new('', [
    .toggle(
      'Automatically pull',
      "Keeps this project's default branch current when the checkout has no local changes or commits.",
      key: Key('automatic-pull $root'),
      read: (settings) => settings.autoPull,
      write: (_, on) => .new(autoPull: on),
    ),
  ]),
];

final projectsTexts = [
  actionsText,
  t3JsonIsInvalidText,
  ..._projectSettings('').texts,
  projectAccountText,
];
