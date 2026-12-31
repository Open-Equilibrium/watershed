import 'package:flutter/material.dart';

import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import 'github_accounts_section.dart';
import 'host_model_row.dart';
import 'host_setting_list.dart';
import 'host_settings_pane.dart';

class const SourceControlPane({
  super.key,
  required final HostBackend host,
  final VoidCallback? onSaved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    onSaved: onSaved,
    title: 'Source control & issues',
    groups: sourceControlSettings(host),
  );
}

List<HostSettingGroup> sourceControlSettings([HostBackend? host]) => [
  .new('Commits & pull requests', [
    .choice(
      'Commit and pull request writing',
      _writing(.repoConventions),
      options: const [
        (WritingMode.repoConventions, 'Repository conventions'),
        (WritingMode.conventionalCommits, 'Conventional Commits'),
        (WritingMode.custom, 'Custom instructions'),
      ],
      read: (settings) => settings.writingMode,
      write: (_, mode) => .new(writingMode: mode),
      says: (settings) => _writing(settings.writingMode),
      below: (settings, save) => settings.writingMode == .custom
          ? CommitTextField(
              key: const Key('source-control-instructions'),
              hint: 'Keep commit subjects under 60 characters. Keep pull request descriptions short and plain.',
              dense: false,
              keepsEntry: true,
              minLines: 3,
              maxLines: 6,
              value: settings.customInstructions,
              onCommit: (words) => save(.new(customInstructions: words)),
            )
          : null,
    ),
    .toggle(
      'Review guides (beta)',
      'Add a Guide tab to pull requests. An agent explains the changes and points out decisions that need review. The source control writer model reads the pull request, or Codex or Claude if that model cannot.',
      key: const Key('review-guides'),
      read: (settings) => settings.reviewGuides,
      write: (_, on) => .new(reviewGuides: on),
    ),
    .toggle(
      'Follow pull request templates',
      'Use the repository’s pull request template when it has one.',
      key: const Key('follow-templates'),
      read: (settings) => settings.followTemplates,
      write: (_, on) => .new(followTemplates: on),
    ),
    .new(
      sourceControlWriterModelText,
      (_, _) => HostModelRow(host: host!, model: .writer),
    ),
  ]),
  .new('Merging', [
    .choice(
      'Default merge method',
      'Pull requests start with this method. Last selected reuses whatever you chose most recently on this device.',
      options: const [
        (DefaultMergeMethod.lastSelected, 'Last selected'),
        (DefaultMergeMethod.merge, 'Merge'),
        (DefaultMergeMethod.squash, 'Squash and merge'),
        (DefaultMergeMethod.rebase, 'Rebase and merge'),
      ],
      read: (settings) => settings.mergeMethod,
      write: (_, method) => .new(mergeMethod: method),
    ),
    .toggle(
      'Remove agent credits when merging',
      'Remove recognized agent credit lines from merge and squash messages on hosts that support it, keeping human co-authors. Includes auto-merge. Excludes merge queues, stack merges, and existing commits.',
      key: const Key('remove-agent-credits'),
      read: (settings) => settings.removeAgentCredits,
      write: (_, on) => .new(removeAgentCredits: on),
    ),
  ]),
  .new('Background', [
    .number(
      'Git fetch interval',
      'Refresh remote branch status in the background, every so many seconds. 0 turns it off.',
      key: const Key('git-fetch-seconds'),
      read: (settings) => settings.gitFetchSeconds,
      write: (_, seconds) => .new(gitFetchSeconds: seconds),
      max: 86400,
    ),
    .new(githubAccountsText, (_, _) => GitHubAccountsSection(host: host!)),
  ]),
];

String _writing(WritingMode mode) => switch (mode) {
  .repoConventions => "Commit messages and pull request titles and descriptions match each project's history.",
  .conventionalCommits => 'Conventional Commit prefixes, with short pull request titles and descriptions.',
  .custom => 'Your instructions shape commit messages and pull request titles and descriptions.',
};
