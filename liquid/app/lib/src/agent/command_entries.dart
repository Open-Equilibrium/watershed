import 'dart:async';

import 'package:flutter/material.dart';

import '../capabilities/area_state.dart';
import '../capabilities/sync_report.dart' show serverName;
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/tumbled.dart';
import '../workspace/command_center.dart';
import 'checkout_pull_request.dart';
import 'copy_reference.dart';
import 'git_actions.dart';
import 'project_picker.dart' show ProjectChoice;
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
        open(LucideIcons.plug, serverName(entry.name), 'MCP server', entry.id),
    ],
  ];
}

List<CommandAction> shellActions(
  ShortcutSettings keys,
  Map<Command, VoidCallback> actions, {
  required VoidCallback onTheme,
}) {
  CommandAction action(IconData icon, String label, Command command) => (
    icon: icon,
    label: label,
    keys: keys.label(command),
    disabled: null,
    searched: command != Command.filePicker,
    run: () async => actions[command]!(),
  );
  return [
    if (actions.containsKey(Command.filePicker))
      action(LucideIcons.file, 'Go to file', Command.filePicker),
    action(LucideIcons.arrowLeft, 'Go back', Command.goBack),
    action(LucideIcons.arrowRight, 'Go forward', Command.goForward),
    action(LucideIcons.arrowRight, 'Focus next area', Command.nextArea),
    action(LucideIcons.arrowLeft, 'Focus previous area', Command.previousArea),
    (
      icon: LucideIcons.palette,
      label: 'Change theme',
      keys: null,
      disabled: null,
      searched: false,
      run: () async => onTheme(),
    ),
  ];
}

List<CommandAction> threadActions(
  BuildContext context,
  SessionState? state, {
  required CopyReference? copies,
  required String copyKeys,
  required ValueChanged<AgentPage> onPage,
  required VoidCallback onPullRequest,
  required VoidCallback onSubagents,
  required ValueChanged<ProjectChoice> onNewThread,
  required VoidCallback onAddProject,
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
  ]) => (
    icon: icon,
    label: label,
    keys: null,
    disabled: disabled,
    searched: false,
    run: run,
  );
  final address = state.startAddress;
  final environment = state.environmentOf(address);
  CommandAction start(String place, String? root) => (
    icon: root == null ? LucideIcons.messageSquarePlus : LucideIcons.squarePen,
    label: 'New thread $place',
    keys: null,
    disabled: null,
    searched: true,
    run: () async =>
        onNewThread((address: address, environment: environment, root: root)),
  );
  CommandAction copy(CopyReference reference, String? keys) => (
    icon: LucideIcons.link,
    label: 'Copy ${reference.name}',
    keys: keys,
    disabled: null,
    searched: true,
    run: () => copyAndTell(state, reference),
  );
  CommandAction page(IconData icon, String label, AgentPage page) =>
      action(icon, label, () async => onPage(page));
  return [
    for (final root in state.projects.roots.value)
      start('in ${projectName(root)}', root),
    start('without a project', null),
    action(LucideIcons.folderPlus, 'Add project', () async => onAddProject()),
    action(
      LucideIcons.bot,
      'Show subagents',
      () async => onSubagents(),
      thread.lineage.value?.subagents.isNotEmpty ?? false
          ? null
          : 'This thread has no subagents yet.',
    ),
    if (copies != null) copy(copies, copyKeys),
    if (threadReference(state) case final link?
        when copies != null && copies.name != link.name)
      copy(link, null),
    if (thread.session != null)
      action(
        LucideIcons.rotateCcw,
        'Restart agent session',
        thread.restartSession,
      ),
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
