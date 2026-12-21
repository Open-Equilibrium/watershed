import 'dart:async';

import 'package:flutter/material.dart';

import '../capabilities/area_state.dart';
import '../capabilities/glyphs.dart';
import '../capabilities/sync_report.dart' show serverName;
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/tumbled.dart';
import '../workspace/command_center.dart';
import 'checkout_pull_request.dart';
import 'git_actions.dart';
import 'side_pages.dart';

List<CommandOpen> capabilityOpens(
  CapabilitiesState? caps, {
  required VoidCallback onArea,
  required ValueChanged<String> onEntry,
}) {
  if (caps == null) return const [];
  final tree = caps.tree.value;
  CommandOpen open(Object icon, String label, String detail, String id) => (
    id: id,
    icon: icon,
    label: label,
    detail: detail,
    always: false,
    run: () async => onEntry(id),
  );
  return [
    (
      id: null,
      icon: TumbledGlyph.capabilities,
      label: 'Capabilities',
      detail: null,
      always: true,
      run: () async => onArea(),
    ),
    if (tree != null) ...[
      for (final entry in tree.instructions)
        open(LucideIcons.fileText, entry.name, 'Instruction', entry.id),
      for (final skill in tree.skills)
        open(LucideIcons.folder, skill.name, 'Skill', skill.id),
      for (final entry in tree.mcpServers)
        open(
          CapabilityGlyphs.server,
          serverName(entry.name),
          'MCP server',
          entry.id,
        ),
    ],
  ];
}

List<CommandAction> threadActions(
  BuildContext context,
  SessionState? state, {
  required ValueChanged<AgentPage> onPage,
  required VoidCallback onPullRequest,
}) {
  if (state == null) return const [];
  final thread = state.thread;
  final git = thread.git.value;
  final status = git.status.value;
  final gitThread = git.gitThread;
  final initialize = gitInitOffer(state, git);
  CommandAction action(
    IconData icon,
    String label,
    Future<void> Function() run, [
    String? disabled,
  ]) => (icon: icon, label: label, disabled: disabled, run: run);
  CommandAction page(IconData icon, String label, AgentPage page) =>
      action(icon, label, () async => onPage(page));
  return [
    if (state.otherGitHosts.any) ...[
      page(LucideIcons.gitPullRequest, 'Pull requests', AgentPage.pullRequests),
      page(LucideIcons.circleDot, 'Issues', AgentPage.issues),
    ],
    page(LucideIcons.gitBranch, 'Workflows', AgentPage.workflows),
    if (gitThread && !thread.draft && status?.pullRequest != null)
      action(
        LucideIcons.gitPullRequest,
        'Pull request of this thread',
        () async => onPullRequest(),
      ),
    if (gitThread && status != null)
      action(
        LucideIcons.gitPullRequestArrow,
        'Checkout pull request…',
        () => showCheckoutPullRequestDialog(
          context,
          state,
          status,
          thread: thread,
        ),
      ),
    if (initialize.offered)
      action(
        LucideIcons.gitBranchPlus,
        'Initialize Git',
        git.initialize,
        initialize.blocked,
      ),
  ];
}
