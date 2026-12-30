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

List<CommandItem> capabilityOpens(
  CapabilitiesState? caps, {
  required VoidCallback onArea,
  required ValueChanged<String> onEntry,
}) {
  if (caps == null) return const [];
  final tree = caps.tree.value;
  CommandItem open(Object icon, String label, String detail, String id) =>
      CommandItem(
        id: id,
        group: 'Open',
        icon: icon,
        label: label,
        detail: detail,
        run: () async => onEntry(id),
      );
  return [
    CommandItem(
      group: 'Open',
      icon: TumbledGlyph.capabilities,
      label: 'Capabilities',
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

List<CommandItem> shellActions(
  ShortcutSettings keys,
  Map<Command, VoidCallback> actions, {
  required VoidCallback onTheme,
}) {
  CommandItem action(IconData icon, String label, Command command) =>
      CommandItem(
        group: 'Do',
        icon: icon,
        label: label,
        keys: keys.label(command),
        searched: command != .filePicker,
        run: () async => actions[command]!(),
      );
  return [
    if (actions.containsKey(Command.filePicker))
      action(LucideIcons.file, 'Go to file', .filePicker),
    action(LucideIcons.arrowLeft, 'Go back', .goBack),
    action(LucideIcons.arrowRight, 'Go forward', .goForward),
    action(LucideIcons.arrowRight, 'Focus next area', .nextArea),
    action(LucideIcons.arrowLeft, 'Focus previous area', .previousArea),
    CommandItem(
      group: 'Do',
      icon: LucideIcons.palette,
      label: 'Change theme',
      run: () async => onTheme(),
    ),
  ];
}

List<CommandItem> threadActions(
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
  CommandItem action(
    IconData icon,
    String label,
    Future<void> Function() run, [
    String? disabled,
  ]) => CommandItem(
    group: 'Do',
    icon: icon,
    label: label,
    disabled: disabled,
    run: run,
  );
  final address = state.startAddress;
  final environment = state.environmentOf(address);
  CommandItem start(String place, String? root) => CommandItem(
    group: 'Do',
    icon: root == null ? LucideIcons.messageSquarePlus : LucideIcons.squarePen,
    label: 'New thread $place',
    searched: true,
    run: () async =>
        onNewThread((address: address, environment: environment, root: root)),
  );
  CommandItem copy(CopyReference reference, String? keys) => CommandItem(
    group: 'Do',
    icon: LucideIcons.link,
    label: 'Copy ${reference.name}',
    keys: keys,
    searched: true,
    run: () => copyAndTell(state, reference),
  );
  CommandItem page(IconData icon, String label, AgentPage page) =>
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
    if (state.gitHosts.any) ...[
      page(LucideIcons.gitPullRequest, 'Pull requests', .pullRequests),
      page(LucideIcons.circleDot, 'Issues', .issues),
    ],
    page(LucideIcons.gitBranch, 'Workflows', .workflows),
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
