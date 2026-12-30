import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../theme/tokens.g.dart';
import 'github_accounts_section.dart';
import 'host_model_row.dart';
import 'host_settings_pane.dart';
import 'number_field.dart';

const _defaultGitFetchSeconds = 30;
const _mostGitFetchSeconds = 86400;

class const SourceControlPane({
  super.key,
  required final HostBackend host,
  final VoidCallback? onSaved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Source control & issues',
    onSaved: onSaved,
    builder: (context, settings, save) => Column(
      crossAxisAlignment: .start,
      children: [
        const SettingsSectionTitle('Commits & pull requests'),
        SettingRow(
          title: 'Commit and pull request writing',
          description: _writingDescription(settings.writingMode),
          reset: settings.writingMode == .repoConventions
              ? null
              : SettingResetIcon(
                  label: 'Reset commit and pull request writing to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      writingMode: .repoConventions,
                      settleAfterOff: false,
                    ),
                  ),
                ),
          below: Segments<WritingMode>(
            options: const [
              (.repoConventions, 'Repository conventions'),
              (.conventionalCommits, 'Conventional Commits'),
              (.custom, 'Custom instructions'),
            ],
            selected: settings.writingMode,
            dense: true,
            onSelect: (mode) => save(
              BridgeHostSettingsPatch(writingMode: mode, settleAfterOff: false),
            ),
          ),
        ),
        if (settings.writingMode == .custom)
          Padding(
            padding: const .only(bottom: WsMetrics.space5),
            child: CommitTextField(
              key: const Key('source-control-instructions'),
              hint: 'Keep commit subjects under 60 characters. Keep pull request descriptions short and plain.',
              dense: false,
              keepsEntry: true,
              minLines: 3,
              maxLines: 6,
              value: settings.customInstructions,
              onCommit: (text) => save(
                BridgeHostSettingsPatch(
                  customInstructions: text,
                  settleAfterOff: false,
                ),
              ),
            ),
          ),
        switchSetting(
          reviewGuidesText,
          key: const Key('review-guides'),
          value: settings.reviewGuides,
          onChanged: (on) => save(
            BridgeHostSettingsPatch(reviewGuides: on, settleAfterOff: false),
          ),
        ),
        switchSetting(
          followPullRequestTemplatesText,
          key: const Key('follow-templates'),
          resetLabel: 'Reset pull request templates to default',
          defaultValue: true,
          value: settings.followTemplates,
          onChanged: (on) => save(
            BridgeHostSettingsPatch(followTemplates: on, settleAfterOff: false),
          ),
        ),
        WriterModelRow(host: host),
        const SettingsSectionTitle('Merging'),
        SettingRow.text(
          defaultMergeMethodText,
          reset: settings.mergeMethod == .lastSelected
              ? null
              : SettingResetIcon(
                  label: 'Reset default merge method to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      settleAfterOff: false,
                      mergeMethod: .lastSelected,
                    ),
                  ),
                ),
          below: Segments<DefaultMergeMethod>(
            options: _mergeMethods,
            selected: settings.mergeMethod,
            dense: true,
            onSelect: (method) => save(
              BridgeHostSettingsPatch(
                settleAfterOff: false,
                mergeMethod: method,
              ),
            ),
          ),
        ),
        switchSetting(
          removeAgentCreditsText,
          key: const Key('remove-agent-credits'),
          resetLabel: 'Reset remove agent credits when merging to default',
          defaultValue: false,
          value: settings.removeAgentCredits,
          onChanged: (on) => save(
            BridgeHostSettingsPatch(
              settleAfterOff: false,
              removeAgentCredits: on,
            ),
          ),
        ),
        const SettingsSectionTitle('Background'),
        SettingRow.text(
          gitFetchIntervalText,
          reset: settings.gitFetchSeconds == _defaultGitFetchSeconds
              ? null
              : SettingResetIcon(
                  label: 'Reset Git fetch interval to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      settleAfterOff: false,
                      gitFetchSeconds: _defaultGitFetchSeconds,
                    ),
                  ),
                ),
          control: NumberField(
            key: const Key('git-fetch-seconds'),
            value: settings.gitFetchSeconds,
            max: _mostGitFetchSeconds,
            onCommit: (seconds) => save(
              BridgeHostSettingsPatch(
                settleAfterOff: false,
                gitFetchSeconds: seconds,
              ),
            ),
          ),
        ),
        GitHubAccountsSection(host: host),
      ],
    ),
  );
}

String _writingDescription(WritingMode mode) => switch (mode) {
  .repoConventions => "Commit messages and pull request titles and descriptions match each project's history.",
  .conventionalCommits => 'Conventional Commit prefixes, with short pull request titles and descriptions.',
  .custom => 'Your instructions shape commit messages and pull request titles and descriptions.',
};

const _mergeMethods = [
  (DefaultMergeMethod.lastSelected, 'Last selected'),
  (DefaultMergeMethod.merge, 'Merge'),
  (DefaultMergeMethod.squash, 'Squash and merge'),
  (DefaultMergeMethod.rebase, 'Rebase and merge'),
];

const removeAgentCreditsText = SettingText(
  'Remove agent credits when merging',
  'Remove recognized agent credit lines from merge and squash messages on hosts that support it, keeping human co-authors. Includes auto-merge. Excludes merge queues, stack merges, and existing commits.',
);

const defaultMergeMethodText = SettingText(
  'Default merge method',
  'Pull requests start with this method. Last selected reuses whatever you chose most recently on this device.',
);

const gitFetchIntervalText = SettingText(
  'Git fetch interval',
  'Refresh remote branch status in the background, every so many seconds. 0 turns it off.',
);

const followPullRequestTemplatesText = SettingText(
  'Follow pull request templates',
  'Use the repository’s pull request template when it has one.',
);

const reviewGuidesText = SettingText(
  'Review guides (beta)',
  'Add a Guide tab to pull requests. An agent explains the changes and points out decisions that need review. The source control writer model reads the pull request, or Codex or Claude if that model cannot.',
);

const sourceControlTexts = [
  reviewGuidesText,
  followPullRequestTemplatesText,
  sourceControlWriterModelText,
  githubAccountsText,
  defaultMergeMethodText,
  removeAgentCreditsText,
  gitFetchIntervalText,
];
