import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import 'host_settings_pane.dart';

class const WorktreesPane({super.key, required final HostBackend host})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Worktrees',
    builder: (context, settings, save) => Column(
      crossAxisAlignment: .start,
      children: [
        const SettingsSectionTitle('Creation'),
        textSetting(
          worktreeLocationText,
          fieldKey: const Key('worktree-location'),
          value: settings.worktreesDirectory,
          hint: 'Default',
          resetLabel: 'Reset worktree location to default',
          onCommit: (value) => save(
            BridgeHostSettingsPatch(
              settleAfterOff: false,
              worktreesDirectory: value,
            ),
          ),
        ),
        switchSetting(
          startFromRemoteText,
          key: const Key('start-from-remote'),
          resetLabel: 'Reset new worktrees start from remote to default',
          defaultValue: true,
          value: settings.startFromRemote,
          onChanged: (on) => save(
            BridgeHostSettingsPatch(startFromRemote: on, settleAfterOff: false),
          ),
        ),
        SettingsFold(
          title: 'Advanced',
          children: [
            SettingRow.text(
              submodulesText,
              control: Row(
                mainAxisSize: .min,
                children: [
                  Segments<WorktreeSubmodules>(
                    dense: true,
                    options: const [
                      (.inherit, 'Inherit'),
                      (.recursive, 'Recursive'),
                      (.topLevel, 'Top level only'),
                      (.skip, 'Skip'),
                    ],
                    selected: settings.worktreeSubmodules,
                    onSelect: (submodules) => save(
                      BridgeHostSettingsPatch(
                        worktreeSubmodules: submodules,
                        settleAfterOff: false,
                      ),
                    ),
                  ),
                  if (settings.worktreeSubmodules != .inherit)
                    SettingResetIcon(
                      label: 'Reset worktree submodules to default',
                      onPressed: () => save(
                        const BridgeHostSettingsPatch(
                          worktreeSubmodules: .inherit,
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
          control: settings.branchNamingMode == .static_
              ? null
              : SettingResetIcon(
                  label: 'Reset branch naming to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      branchNamingMode: .static_,
                      settleAfterOff: false,
                    ),
                  ),
                ),
          below: Column(
            crossAxisAlignment: .start,
            children: [
              Segments<BranchNamingMode>(
                dense: true,
                options: const [
                  (.static_, 'Static prefix'),
                  (.semantic, 'Semantic prefix'),
                  (.custom, 'Custom instructions'),
                ],
                selected: settings.branchNamingMode,
                onSelect: (mode) => save(
                  BridgeHostSettingsPatch(
                    branchNamingMode: mode,
                    settleAfterOff: false,
                  ),
                ),
              ),
              if (settings.branchNamingMode == .semantic)
                const Padding(
                  padding: .only(top: 8),
                  child: Text(
                    'The model chooses a prefix that describes the work, such as feat/add-search, fix/login-timeout, or refactor/auth.',
                  ),
                ),
            ],
          ),
        ),
        if (settings.branchNamingMode == .static_)
          textSetting(
            branchPrefixText,
            fieldKey: const Key('branch-prefix'),
            value: settings.branchNamePrefix,
            hint: 'No prefix',
            resetLabel: 'Reset branch prefix to default',
            defaultValue: 't3',
            onCommit: (value) => save(
              BridgeHostSettingsPatch(
                settleAfterOff: false,
                branchNamePrefix: value,
              ),
            ),
          ),
        if (settings.branchNamingMode == .custom)
          textSetting(
            branchNamingInstructionsText,
            fieldKey: const Key('branch-naming-instructions'),
            value: settings.branchNameInstructions,
            hint:
                'Use julius/ followed by the issue ID and a short description.',
            resetLabel: 'Reset branch naming instructions to default',
            multiline: true,
            onCommit: (value) => save(
              BridgeHostSettingsPatch(
                settleAfterOff: false,
                branchNameInstructions: value,
              ),
            ),
          ),
        ..._cleanup(settings, save),
      ],
    ),
  );

  List<Widget> _cleanup(
    BridgeHostSettings settings,
    ValueChanged<BridgeHostSettingsPatch> save,
  ) {
    Widget cleanupSwitch(
      SettingText text,
      Key key,
      bool value,
      BridgeHostSettingsPatch Function(bool) patch,
    ) => SettingRow.text(
      text,
      control: settings.worktreePolicyOverrides
          ? _ReadOnlyValue(onOff(value), key: key)
          : SettingSwitch(
              key: key,
              value: value,
              onChanged: (on) => save(patch(on)),
            ),
    );

    Widget retentionRow(
      SettingText text,
      String state,
      BridgeRetention value,
      int minimum,
      BridgeHostSettingsPatch Function(BridgeRetention) patch,
    ) {
      final key = Key('delete-$state-worktrees');
      return SettingRow.text(
        text,
        control: settings.worktreePolicyOverrides
            ? _ReadOnlyValue(retentionText(value), key: key)
            : RetentionField(
                switchKey: key,
                fieldKey: Key('$state-worktree-days'),
                retention: value,
                minimum: minimum,
                onChanged: (next) => save(patch(next)),
              ),
      );
    }

    return [
      const SettingsSectionTitle('Cleanup'),
      if (settings.worktreePolicyOverrides)
        const WarningNotice(worktreeCleanupPolicyText),
      cleanupSwitch(
        deleteWorktreesWithDeletedThreadsText,
        const Key('delete-deleted-worktrees'),
        settings.worktreeOnDelete,
        (on) => BridgeHostSettingsPatch(
          worktreeOnDelete: on,
          settleAfterOff: false,
        ),
      ),
      cleanupSwitch(
        deleteMergedWorktreesText,
        const Key('delete-merged-worktrees'),
        settings.worktreeOnMerge,
        (on) =>
            BridgeHostSettingsPatch(worktreeOnMerge: on, settleAfterOff: false),
      ),
      retentionRow(
        deleteInactiveWorktreesText,
        'inactive',
        settings.worktreeAfter,
        1,
        (value) => BridgeHostSettingsPatch(
          worktreeAfter: value,
          settleAfterOff: false,
        ),
      ),
      SettingsFold(
        title: 'Advanced',
        children: [
          retentionRow(
            deleteSettledWorktreesText,
            'settled',
            settings.worktreeSettledAfter,
            0,
            (value) => BridgeHostSettingsPatch(
              worktreeSettledAfter: value,
              settleAfterOff: false,
            ),
          ),
          cleanupSwitch(
            deleteUnchangedWorktreesText,
            const Key('delete-unchanged-worktrees'),
            settings.worktreeUnchanged,
            (on) => BridgeHostSettingsPatch(
              worktreeUnchanged: on,
              settleAfterOff: false,
            ),
          ),
          SettingRow(
            title: 'Keep worktrees with local changes',
            description: switch (settings.worktreeKeepWhen) {
              .anyLocalFiles => 'Includes ignored files, except node_modules.',
              .trackedChanges =>
                'Deletes untracked and ignored files, including .env.',
              .uncommittedChanges => 'Keeps edits and untracked files. Deletes ignored files, including .env.',
            },
            below: settings.worktreePolicyOverrides
                ? _ReadOnlyValue(
                    keepWhenOptions
                        .firstWhere(
                          (option) => option.$1 == settings.worktreeKeepWhen,
                        )
                        .$2,
                  )
                : Segments<KeepWhen>(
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
    ];
  }
}

class const RetentionField({
  super.key,
  required final Key switchKey,
  required final Key fieldKey,
  required final BridgeRetention retention,
  required final int minimum,
  required final ValueChanged<BridgeRetention> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: .min,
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
  (KeepWhen.anyLocalFiles, 'Any local files'),
  (KeepWhen.uncommittedChanges, 'Uncommitted changes'),
  (KeepWhen.trackedChanges, 'Edited tracked files'),
];

String onOff(bool on) => on ? 'On' : 'Off';

String retentionText(BridgeRetention retention) =>
    retention.enabled ? '${retention.days} days' : 'Off';

class const _ReadOnlyValue(final String text, {super.key})
    extends StatelessWidget {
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
