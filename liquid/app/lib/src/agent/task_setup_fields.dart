import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/task_setup.dart';
import '../settings/setting_menu.dart';
import '../theme/tokens.g.dart';
import 'dialog_field.dart';
import 'model_picker.dart';
import 'permissions_menu.dart';

const _destinations = [
  (
    BridgeTaskDestination.newThread,
    'New thread each run',
    'Each run starts a new thread with the workspace and model below.',
    '',
  ),
  (
    BridgeTaskDestination.continue_,
    'One thread, continuing the conversation',
    'The first run starts a thread with the workspace and model below. Later '
        'runs continue that conversation.',
    'Each run continues this conversation, in its workspace and with its '
        'current model and permissions.',
  ),
  (
    BridgeTaskDestination.freshSession,
    'One thread, fresh session each run',
    'The first run starts a thread with the workspace and model below. Later '
        'runs post there, each in a fresh session without earlier runs’ '
        'context.',
    'Each run starts a fresh session in this thread, without earlier runs’ '
        'context.',
  ),
];

const _places = [
  (TaskPlace.newWorktree, 'Create a new worktree'),
  (TaskPlace.checkout, 'Use the project checkout'),
  (TaskPlace.worktree, 'Use a specific checkout'),
];

class TaskProjectFields extends StatelessWidget {
  const TaskProjectFields(this.draft, {super.key});

  final TaskSetupDraft draft;

  @override
  Widget build(BuildContext context) {
    final project = draft.project;
    final projects = draft.projects;
    return Column(
      spacing: WsMetrics.space4,
      children: [
        if (draft.hosts.length > 1)
          DialogField(
            'Runs on',
            child: SettingMenu(
              title: 'Runs on',
              shown: draft.hostName(draft.on),
              disabledReason: draft.isNew
                  ? null
                  : 'A task stays on its agent host',
              entries: (choose) => [
                for (final host in draft.hosts)
                  MenuRow(
                    label: draft.hostName(host),
                    checked: identical(host, draft.on),
                    onTap: () => choose(() => draft.chooseHost(host)),
                  ),
              ],
            ),
          ),
        if (draft.problem case final problem?) ...[
          WarningNotice('Could not read the projects: $problem', danger: true),
          GhostButton(
            label: 'Try again',
            onPressed: () => unawaited(draft.load()),
          ),
        ] else if (projects == null)
          const LoadingRow()
        else
          DialogField(
            'Project',
            notes: [?project?.root],
            child: SettingMenu(
              title: 'Project',
              shown:
                  project?.title ??
                  (draft.isNew ? 'Select a project' : 'Archived project'),
              disabledReason: projects.isEmpty
                  ? 'This agent host has no project yet'
                  : null,
              entries: (choose) => [
                for (final offered in projects)
                  MenuRow(
                    label: offered.title,
                    description: offered.root,
                    checked: offered == project,
                    onTap: () => choose(() => draft.chooseProject(offered)),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}

class TaskSetupFields extends StatelessWidget {
  const TaskSetupFields(this.draft, {super.key});

  final TaskSetupDraft draft;

  @override
  Widget build(BuildContext context) {
    final (_, name, meaning, bound) = _destinations.firstWhere(
      (choice) => choice.$1 == draft.destination,
    );
    return Column(
      spacing: WsMetrics.space4,
      children: [
        DialogField(
          'Destination',
          notes: [
            if (draft.usesThread) ...[
              bound,
              'Deleting the thread also deletes this task.',
            ] else
              meaning,
          ],
          child: SettingMenu(
            title: 'Destination',
            shown: name,
            entries: (choose) => [
              for (final (choice, name, _, _) in _destinations)
                MenuRow(
                  label: name,
                  wrap: true,
                  checked: choice == draft.destination,
                  onTap: () => choose(() => draft.chooseDestination(choice)),
                ),
            ],
          ),
        ),
        if (!draft.usesThread) ..._start(),
      ],
    );
  }

  List<Widget> _start() => [
    DialogField(
      'Workspace',
      child: SettingMenu(
        title: 'Workspace',
        shown: _places.firstWhere((place) => place.$1 == draft.place).$2,
        entries: (choose) => [
          for (final (place, name) in _places)
            MenuRow(
              label: name,
              checked: place == draft.place,
              disabledReason:
                  place == TaskPlace.newWorktree && draft.refs.isEmpty
                  ? 'No branch was found in this project'
                  : null,
              onTap: () => choose(() => draft.choosePlace(place)),
            ),
        ],
      ),
    ),
    if (draft.place == TaskPlace.newWorktree)
      DialogField(
        'Base branch',
        child: SettingMenu(
          title: 'Base branch',
          shown: switch (draft.base) {
            final base? when draft.fromOrigin => '$base, from origin',
            final base? => base,
            null => 'Select a branch',
          },
          entries: (choose) => [
            MenuRow(
              label: 'Start from origin',
              checked: draft.fromOrigin,
              onTap: () => choose(draft.toggleFromOrigin),
            ),
            const MenuDivider(),
            for (final ref in draft.refs)
              MenuRow(
                label: ref.shown,
                checked: ref.name == draft.base,
                onTap: () => choose(() => draft.chooseBase(ref.name)),
              ),
          ],
        ),
      ),
    if (draft.place == TaskPlace.worktree)
      DialogField(
        'Checkout path',
        child: TextField(
          key: const Key('task-checkout'),
          controller: draft.path,
          decoration: const InputDecoration(isDense: true),
        ),
      ),
    DialogField(
      'Model',
      child: ModelMenu(
        providers: draft.providers,
        favorites: draft.favorites,
        choice: draft.model,
        onChanged: draft.chooseModel,
        onFavorite: draft.toggleFavorite,
      ),
    ),
    DialogField(
      'Permissions',
      notes: [permissionsText(draft.permissions).$2],
      child: PermissionsMenu(
        value: draft.permissions,
        onChanged: draft.choosePermissions,
      ),
    ),
  ];
}
