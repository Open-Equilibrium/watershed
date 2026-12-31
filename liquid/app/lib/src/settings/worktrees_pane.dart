import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../theme/tokens.g.dart';
import 'host_setting_list.dart';
import 'host_settings_pane.dart';
import 'number_field.dart';

class const WorktreesPane({super.key, required final HostBackend host})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Worktrees',
    groups: worktreeSettings,
  );
}

final worktreeSettings = <HostSettingGroup>[
  .new('Creation', [
    .words(
      'Worktree location',
      'Folder where new worktrees are created, on any drive, such as D:\\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use the T3 home folder.',
      key: const Key('worktree-location'),
      read: (settings) => settings.worktreesDirectory,
      write: (_, folder) => .new(worktreesDirectory: folder),
      hint: 'Default',
    ),
    .toggle(
      'Start from remote',
      'Uses the latest commit of the base branch’s tracked remote branch, even if its name differs. Otherwise uses the same-named branch on origin. Uses your local branch if that remote branch is missing.',
      key: const Key('start-from-remote'),
      read: (settings) => settings.startFromRemote,
      write: (_, on) => .new(startFromRemote: on),
    ),
  ]),
  .new('Advanced', folded: true, [
    .choice(
      'Submodules',
      'How new worktrees populate git submodules. Projects and their t3.json can override it.',
      options: const [
        (WorktreeSubmodules.inherit, 'Inherit'),
        (WorktreeSubmodules.recursive, 'Recursive'),
        (WorktreeSubmodules.topLevel, 'Top level only'),
        (WorktreeSubmodules.skip, 'Skip'),
      ],
      read: (settings) => settings.worktreeSubmodules,
      write: (_, submodules) => .new(worktreeSubmodules: submodules),
      wide: false,
    ),
  ]),
  .new('Branches', [
    .choice(
      'Worktree branch naming',
      'Choose how new worktree branches are named from your first message.',
      options: const [
        (BranchNamingMode.static_, 'Static prefix'),
        (BranchNamingMode.semantic, 'Semantic prefix'),
        (BranchNamingMode.custom, 'Custom instructions'),
      ],
      read: (settings) => settings.branchNamingMode,
      write: (_, mode) => .new(branchNamingMode: mode),
      below: (settings, _) => settings.branchNamingMode == .semantic
          ? const Text(
              'The model chooses a prefix that describes the work, such as feat/add-search, fix/login-timeout, or refactor/auth.',
            )
          : null,
    ),
    .words(
      'Branch prefix',
      'For example, t3 or t3/ produces t3/add-search. Leave empty for no prefix.',
      key: const Key('branch-prefix'),
      shown: (settings) => settings.branchNamingMode == .static_,
      read: (settings) => settings.branchNamePrefix,
      write: (_, prefix) => .new(branchNamePrefix: prefix),
      hint: 'No prefix',
    ),
    .words(
      'Branch naming instructions',
      'Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.',
      key: const Key('branch-naming-instructions'),
      shown: (settings) => settings.branchNamingMode == .custom,
      read: (settings) => settings.branchNameInstructions,
      write: (_, words) => .new(branchNameInstructions: words),
      hint: 'Use julius/ followed by the issue ID and a short description.',
      lines: 4,
    ),
  ]),
  .new(
    'Cleanup',
    note: (settings) => settings.worktreePolicyOverrides
        ? const WarningNotice(
            'The T3 project policy applies, so these rules are read-only here.',
          )
        : null,
    [
      _cleanup(
        'Delete worktrees with deleted threads',
        'Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.',
        'delete-deleted-worktrees',
        (settings) => settings.worktreeOnDelete,
        (on) => .new(worktreeOnDelete: on),
      ),
      _cleanup(
        'Delete merged worktrees',
        'Remove worktrees whose pull request is merged and whose commits are included in the default branch.',
        'delete-merged-worktrees',
        (settings) => settings.worktreeOnMerge,
        (on) => .new(worktreeOnMerge: on),
      ),
      _retention(
        'Delete inactive worktrees',
        'Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.',
        'inactive',
        1,
        (settings) => settings.worktreeAfter,
        (after) => .new(worktreeAfter: after),
      ),
    ],
  ),
  .new('Advanced', folded: true, [
    _retention(
      'Delete settled worktrees',
      'Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.',
      'settled',
      0,
      (settings) => settings.worktreeSettledAfter,
      (after) => .new(worktreeSettledAfter: after),
    ),
    _cleanup(
      'Delete unchanged worktrees',
      'Remove worktrees with no commits beyond the default branch.',
      'delete-unchanged-worktrees',
      (settings) => settings.worktreeUnchanged,
      (on) => .new(worktreeUnchanged: on),
    ),
    .choice(
      'Keep worktrees with local changes',
      _keeps(.uncommittedChanges),
      options: _keepWhen,
      read: (settings) => settings.worktreeKeepWhen,
      write: (_, keep) => .new(worktreeKeepWhen: keep),
      says: (settings) => _keeps(settings.worktreeKeepWhen),
      fixed: (settings) => _policy(
        settings,
        _keepWhen
            .firstWhere((option) => option.$1 == settings.worktreeKeepWhen)
            .$2,
      ),
    ),
  ]),
];

String? _policy(BridgeHostSettings settings, String value) =>
    settings.worktreePolicyOverrides ? value : null;

HostSetting _cleanup(
  String title,
  String description,
  String key,
  bool Function(BridgeHostSettings settings) read,
  BridgeHostSettingsPatch Function(bool on) write,
) => .toggle(
  title,
  description,
  key: Key(key),
  read: read,
  write: (_, on) => write(on),
  fixed: (settings) => _policy(settings, read(settings) ? 'On' : 'Off'),
);

HostSetting _retention(
  String title,
  String description,
  String state,
  int minimum,
  BridgeRetention Function(BridgeHostSettings settings) read,
  BridgeHostSettingsPatch Function(BridgeRetention after) write,
) {
  final key = Key('delete-$state-worktrees');
  return .of(
    title,
    description,
    key: key,
    read: read,
    write: (_, after) => write(after),
    fixed: (settings) => _policy(settings, switch (read(settings)) {
      BridgeRetention(enabled: true, :final days) => '$days days',
      _ => 'Off',
    }),
    control: (_, after, save) => Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space4,
      children: [
        if (after.enabled)
          NumberField(
            key: Key('$state-worktree-days'),
            value: after.days,
            commitOnBlur: true,
            min: minimum,
            max: 3650,
            onCommit: (days) => save(.new(enabled: true, days: days)),
          ),
        SettingSwitch(
          key: key,
          value: after.enabled,
          onChanged: (on) => save(.new(enabled: on, days: on ? 8 : 0)),
        ),
      ],
    ),
  );
}

const _keepWhen = [
  (KeepWhen.anyLocalFiles, 'Any local files'),
  (KeepWhen.uncommittedChanges, 'Uncommitted changes'),
  (KeepWhen.trackedChanges, 'Edited tracked files'),
];

String _keeps(KeepWhen keep) => switch (keep) {
  .anyLocalFiles => 'Includes ignored files, except node_modules.',
  .trackedChanges => 'Deletes untracked and ignored files, including .env.',
  .uncommittedChanges =>
    'Keeps edits and untracked files. Deletes ignored files, including .env.',
};
