import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import 'host_settings_pane.dart';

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
        SettingRow.text(
          worktreeLocationText,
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
        SettingRow.text(
          startFromRemoteText,
          control: SettingSwitch(
            key: const Key('start-from-remote'),
            resetLabel: 'Reset new worktrees start from remote to default',
            onReset: settings.startFromRemote
                ? null
                : () => save(
                    const BridgeHostSettingsPatch(
                      startFromRemote: true,
                      settleAfterOff: false,
                    ),
                  ),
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
            SettingRow.text(
              submodulesText,
              control: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Segments<BridgeWorktreeSubmodules>(
                    dense: true,
                    options: const [
                      (BridgeWorktreeSubmodules.inherit, 'Inherit'),
                      (BridgeWorktreeSubmodules.recursive, 'Recursive'),
                      (BridgeWorktreeSubmodules.topLevel, 'Top level only'),
                      (BridgeWorktreeSubmodules.skip, 'Skip'),
                    ],
                    selected: settings.worktreeSubmodules,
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
        SettingRow.text(
          worktreeBranchNamingText,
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
          SettingRow.text(
            branchPrefixText,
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
          SettingRow.text(
            branchNamingInstructionsText,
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
        if (settings.worktreePolicyOverrides)
          const WarningNotice(worktreeCleanupPolicyText),
        SettingRow.text(
          deleteWorktreesWithDeletedThreadsText,
          control: settings.worktreePolicyOverrides
              ? _ReadOnlyValue(
                  onOff(settings.worktreeOnDelete),
                  key: const Key('delete-deleted-worktrees'),
                )
              : SettingSwitch(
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
        SettingRow.text(
          deleteMergedWorktreesText,
          control: settings.worktreePolicyOverrides
              ? _ReadOnlyValue(
                  onOff(settings.worktreeOnMerge),
                  key: const Key('delete-merged-worktrees'),
                )
              : SettingSwitch(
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
        SettingRow.text(
          deleteInactiveWorktreesText,
          control: settings.worktreePolicyOverrides
              ? _ReadOnlyValue(
                  retentionText(settings.worktreeAfter),
                  key: const Key('delete-inactive-worktrees'),
                )
              : RetentionField(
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
            SettingRow.text(
              deleteSettledWorktreesText,
              control: settings.worktreePolicyOverrides
                  ? _ReadOnlyValue(
                      retentionText(settings.worktreeSettledAfter),
                      key: const Key('delete-settled-worktrees'),
                    )
                  : RetentionField(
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
            SettingRow.text(
              deleteUnchangedWorktreesText,
              control: settings.worktreePolicyOverrides
                  ? _ReadOnlyValue(
                      onOff(settings.worktreeUnchanged),
                      key: const Key('delete-unchanged-worktrees'),
                    )
                  : SettingSwitch(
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
              below: settings.worktreePolicyOverrides
                  ? _ReadOnlyValue(
                      keepWhenOptions
                          .firstWhere(
                            (option) => option.$1 == settings.worktreeKeepWhen,
                          )
                          .$2,
                    )
                  : Segments<BridgeKeepWhen>(
                      dense: true,
                      options: keepWhenOptions,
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

const keepWhenOptions = [
  (BridgeKeepWhen.anyLocalFiles, 'Any local files'),
  (BridgeKeepWhen.uncommittedChanges, 'Uncommitted changes'),
  (BridgeKeepWhen.trackedChanges, 'Edited tracked files'),
];

String onOff(bool on) => on ? 'On' : 'Off';

String retentionText(BridgeRetention retention) =>
    retention.enabled ? '${retention.days} days' : 'Off';

class _ReadOnlyValue extends StatelessWidget {
  const _ReadOnlyValue(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) =>
      Text(text, style: TextStyle(color: context.ws.textMuted));
}

const worktreeCleanupPolicyText =
    'The T3 project policy applies, so these rules are read-only here.';

const worktreeLocationText = SettingText(
  'Worktree location',
  'Folder where new worktrees are created, on any drive, such as D:\\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use the T3 home folder.',
);
const startFromRemoteText = SettingText(
  'Start from remote',
  'Uses the latest commit of the base branch’s tracked remote branch, even if its name differs. Otherwise uses the same-named branch on origin. Uses your local branch if that remote branch is missing.',
);
const submodulesText = SettingText(
  'Submodules',
  'How new worktrees populate git submodules. Projects and their t3.json can override it.',
);
const worktreeBranchNamingText = SettingText(
  'Worktree branch naming',
  'Choose how new worktree branches are named from your first message.',
);
const branchPrefixText = SettingText(
  'Branch prefix',
  'For example, t3 or t3/ produces t3/add-search. Leave empty for no prefix.',
);
const branchNamingInstructionsText = SettingText(
  'Branch naming instructions',
  'Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.',
);
const deleteWorktreesWithDeletedThreadsText = SettingText(
  'Delete worktrees with deleted threads',
  'Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.',
);
const deleteMergedWorktreesText = SettingText(
  'Delete merged worktrees',
  'Remove worktrees whose pull request is merged and whose commits are included in the default branch.',
);
const deleteInactiveWorktreesText = SettingText(
  'Delete inactive worktrees',
  'Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.',
);
const deleteSettledWorktreesText = SettingText(
  'Delete settled worktrees',
  'Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.',
);
const deleteUnchangedWorktreesText = SettingText(
  'Delete unchanged worktrees',
  'Remove worktrees with no commits beyond the default branch.',
);

const worktreesTexts = [
  worktreeLocationText,
  startFromRemoteText,
  submodulesText,
  worktreeBranchNamingText,
  branchPrefixText,
  branchNamingInstructionsText,
  deleteWorktreesWithDeletedThreadsText,
  deleteMergedWorktreesText,
  deleteInactiveWorktreesText,
  deleteSettledWorktreesText,
  deleteUnchangedWorktreesText,
];
