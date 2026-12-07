import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import 'host_settings_pane.dart';

/// T3 Code's Worktrees page: where and how new worktrees are created, how their branches are named
/// and when worktrees are cleaned up (T3's own settings, ADR-0350).
class WorktreesPane extends StatelessWidget {
  const WorktreesPane({super.key, required this.host});

  final HostBackend host;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Worktrees',
    builder: (context, settings, save) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SettingsSectionTitle('Creation'),
        SettingRow(
          title: 'Worktree location',
          description: 'Folder where new worktrees are created, on any drive, such as D:\\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use the T3 home folder.',
          control: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              SizedBox(
                width: 240,
                child: CommitTextField(
                  key: const Key('worktree-location'),
                  value: settings.worktreesDirectory,
                  hint: 'Default',
                  onCommit: (directory) => save(
                    BridgeHostSettingsPatch(
                      worktreesDirectory: directory,
                      settleAfterOff: false,
                    ),
                  ),
                ),
              ),
              if (settings.worktreesDirectory.isNotEmpty)
                SettingResetIcon(
                  label: 'Reset worktree location to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      worktreesDirectory: '',
                      settleAfterOff: false,
                    ),
                  ),
                ),
            ],
          ),
        ),
        SettingRow(
          title: 'Start from remote',
          description: 'Uses the latest commit of the base branch’s tracked remote branch, even if its name differs. Otherwise uses the same-named branch on origin. Uses your local branch if that remote branch is missing.',
          control: SettingSwitch(
            key: const Key('start-from-remote'),
            value: settings.startFromRemote,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(
                startFromRemote: on,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
        AdvancedFold(
          children: [
            SettingRow(
              title: 'Submodules',
              description: 'How new worktrees populate git submodules. Projects and their t3.json can override it.',
              control: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Segments<BridgeWorktreeSubmodules>(
                    dense: true,
                    options: const [
                      (BridgeWorktreeSubmodules.recursive, 'Recursive'),
                      (BridgeWorktreeSubmodules.topLevel, 'Top level only'),
                      (BridgeWorktreeSubmodules.skip, 'Skip'),
                    ],
                    // Inherit is T3's unset value, which takes t3.json, then recursive.
                    selected:
                        settings.worktreeSubmodules ==
                            BridgeWorktreeSubmodules.inherit
                        ? BridgeWorktreeSubmodules.recursive
                        : settings.worktreeSubmodules,
                    onSelect: (submodules) => save(
                      BridgeHostSettingsPatch(
                        worktreeSubmodules: submodules,
                        settleAfterOff: false,
                      ),
                    ),
                  ),
                  if (settings.worktreeSubmodules !=
                      BridgeWorktreeSubmodules.inherit)
                    SettingResetIcon(
                      label: 'Reset worktree submodules to default',
                      onPressed: () => save(
                        const BridgeHostSettingsPatch(
                          worktreeSubmodules: BridgeWorktreeSubmodules.inherit,
                          settleAfterOff: false,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
        const SettingsSectionTitle('Branches'),
        SettingRow(
          title: 'Worktree branch naming',
          description: 'Choose how new worktree branches are named from your first message.',
          control: settings.branchNamingMode == BridgeBranchNamingMode.static_
              ? null
              : SettingResetIcon(
                  label: 'Reset branch naming to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      branchNamingMode: BridgeBranchNamingMode.static_,
                      settleAfterOff: false,
                    ),
                  ),
                ),
          below: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Segments<BridgeBranchNamingMode>(
                dense: true,
                options: const [
                  (BridgeBranchNamingMode.static_, 'Static prefix'),
                  (BridgeBranchNamingMode.semantic, 'Semantic prefix'),
                  (BridgeBranchNamingMode.custom, 'Custom instructions'),
                ],
                selected: settings.branchNamingMode,
                onSelect: (mode) => save(
                  BridgeHostSettingsPatch(
                    branchNamingMode: mode,
                    settleAfterOff: false,
                  ),
                ),
              ),
              if (settings.branchNamingMode == BridgeBranchNamingMode.semantic)
                const Padding(
                  padding: EdgeInsets.only(top: 8),
                  child: Text(
                    'The model chooses a prefix that describes the work, such as feat/add-search, fix/login-timeout, or refactor/auth.',
                  ),
                ),
            ],
          ),
        ),
        if (settings.branchNamingMode == BridgeBranchNamingMode.static_)
          SettingRow(
            title: 'Branch prefix',
            description: 'For example, t3 or t3/ produces t3/add-search. Leave empty for no prefix.',
            control: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                SizedBox(
                  width: 240,
                  child: CommitTextField(
                    key: const Key('branch-prefix'),
                    value: settings.branchNamePrefix,
                    hint: 'No prefix',
                    onCommit: (prefix) => save(
                      BridgeHostSettingsPatch(
                        branchNamePrefix: prefix,
                        settleAfterOff: false,
                      ),
                    ),
                  ),
                ),
                if (settings.branchNamePrefix != 't3')
                  SettingResetIcon(
                    label: 'Reset branch prefix to default',
                    onPressed: () => save(
                      const BridgeHostSettingsPatch(
                        branchNamePrefix: 't3',
                        settleAfterOff: false,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        if (settings.branchNamingMode == BridgeBranchNamingMode.custom)
          SettingRow(
            title: 'Branch naming instructions',
            description: 'Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.',
            control: settings.branchNameInstructions.isEmpty
                ? null
                : SettingResetIcon(
                    label: 'Reset branch naming instructions to default',
                    onPressed: () => save(
                      const BridgeHostSettingsPatch(
                        branchNameInstructions: '',
                        settleAfterOff: false,
                      ),
                    ),
                  ),
            below: CommitTextField(
              key: const Key('branch-naming-instructions'),
              value: settings.branchNameInstructions,
              hint: 'Use julius/ followed by the issue ID and a short description.',
              minLines: 4,
              maxLines: 4,
              onCommit: (instructions) => save(
                BridgeHostSettingsPatch(
                  branchNameInstructions: instructions,
                  settleAfterOff: false,
                ),
              ),
            ),
          ),
        const SettingsSectionTitle('Cleanup'),
        SettingRow(
          title: 'Delete worktrees with deleted threads',
          description: 'Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.',
          control: SettingSwitch(
            key: const Key('delete-deleted-worktrees'),
            value: settings.worktreeOnDelete,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(
                worktreeOnDelete: on,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
        SettingRow(
          title: 'Delete merged worktrees',
          description: 'Remove worktrees whose pull request is merged and whose commits are included in the default branch.',
          control: SettingSwitch(
            key: const Key('delete-merged-worktrees'),
            value: settings.worktreeOnMerge,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(
                worktreeOnMerge: on,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
        SettingRow(
          title: 'Delete inactive worktrees',
          description: 'Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.',
          control: RetentionField(
            switchKey: const Key('delete-inactive-worktrees'),
            fieldKey: const Key('inactive-worktree-days'),
            retention: settings.worktreeAfter,
            minimum: 1,
            onChanged: (retention) => save(
              BridgeHostSettingsPatch(
                worktreeAfter: retention,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
        AdvancedFold(
          children: [
            SettingRow(
              title: 'Delete settled worktrees',
              description: 'Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.',
              control: RetentionField(
                switchKey: const Key('delete-settled-worktrees'),
                fieldKey: const Key('settled-worktree-days'),
                retention: settings.worktreeSettledAfter,
                minimum: 0,
                onChanged: (retention) => save(
                  BridgeHostSettingsPatch(
                    worktreeSettledAfter: retention,
                    settleAfterOff: false,
                  ),
                ),
              ),
            ),
            SettingRow(
              title: 'Delete unchanged worktrees',
              description:
                  'Remove worktrees with no commits beyond the default branch.',
              control: SettingSwitch(
                key: const Key('delete-unchanged-worktrees'),
                value: settings.worktreeUnchanged,
                onChanged: (on) => save(
                  BridgeHostSettingsPatch(
                    worktreeUnchanged: on,
                    settleAfterOff: false,
                  ),
                ),
              ),
            ),
            SettingRow(
              title: 'Keep worktrees with local changes',
              description: switch (settings.worktreeKeepWhen) {
                BridgeKeepWhen.anyLocalFiles =>
                  'Includes ignored files, except node_modules.',
                BridgeKeepWhen.trackedChanges =>
                  'Deletes untracked and ignored files, including .env.',
                BridgeKeepWhen.uncommittedChanges => 'Keeps edits and untracked files. Deletes ignored files, including .env.',
              },
              below: Segments<BridgeKeepWhen>(
                dense: true,
                options: const [
                  (BridgeKeepWhen.anyLocalFiles, 'Any local files'),
                  (BridgeKeepWhen.uncommittedChanges, 'Uncommitted changes'),
                  (BridgeKeepWhen.trackedChanges, 'Edited tracked files'),
                ],
                selected: settings.worktreeKeepWhen,
                onSelect: (keep) => save(
                  BridgeHostSettingsPatch(
                    worktreeKeepWhen: keep,
                    settleAfterOff: false,
                  ),
                ),
              ),
            ),
          ],
        ),
      ],
    ),
  );
}

/// A cleanup age: a switch that turns the rule on with 8 days, and the days it removes worktrees
/// after. Days outside [minimum] to 3650 are refused where they are typed.
class RetentionField extends StatelessWidget {
  const RetentionField({
    super.key,
    required this.switchKey,
    required this.fieldKey,
    required this.retention,
    required this.minimum,
    required this.onChanged,
  });

  final Key switchKey;
  final Key fieldKey;
  final BridgeRetention retention;
  final int minimum;
  final ValueChanged<BridgeRetention> onChanged;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      if (retention.enabled)
        SizedBox(
          width: 72,
          child: CommitTextField(
            key: fieldKey,
            value: '${retention.days}',
            hint: 'Days',
            validate: (text) {
              final days = int.tryParse(text);
              return days == null || days < minimum || days > 3650
                  ? 'Enter a number from $minimum to 3650'
                  : null;
            },
            onCommit: (text) => onChanged(
              BridgeRetention(enabled: true, days: int.parse(text)),
            ),
          ),
        ),
      const SizedBox(width: 12),
      SettingSwitch(
        key: switchKey,
        value: retention.enabled,
        onChanged: (on) => onChanged(
          on
              ? const BridgeRetention(enabled: true, days: 8)
              : const BridgeRetention(enabled: false, days: 0),
        ),
      ),
    ],
  );
}
