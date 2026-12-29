import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../diff/diff_settings.dart';
import '../session/session_state.dart';
import '../settings_page.dart';
import '../workspace/device_views.dart';
import '../workspace/messages_place.dart';
import '../workspace/repository_list.dart';
import '../workspace/workspace_state.dart';
import 'issues_page.dart';
import 'usage_page.dart';
import 'workflows_page.dart';

enum AgentPage() {
  pullRequests,
  issues,
  usage,
  workflows,
}

class const SidePage({
  super.key,
  required final AgentPage page,
  required final SessionState state,
  required final VoidCallback onClose,
  required final ValueChanged<SettingsSection> onSettings,
  required final ValueListenable<SettingsSection?> settings,
  required final MessagesLists lists,
  required final VoidCallback onAddProject,
  final WorkspaceState? workspace,
  final DiffSettingsController? diffSettings,
}) extends StatelessWidget {
  Widget _list(DeviceViews views) => RepositoryListPage(
    key: ValueKey(views.kind),
    place: () => MessagesPlace(
      memory: lists,
      device: views,
      session: state,
      workspace: workspace,
      onAddProject: onAddProject,
      onSettings: () => onSettings(.sourceControl),
    ),
    onClose: onClose,
    diffSettings: diffSettings,
  );

  @override
  Widget build(BuildContext context) => switch (page) {
    .pullRequests => _list(pullRequestViews),
    .issues => IssuesPage(state: state, onClose: onClose),
    .workflows => WorkflowsPage(
      state: state,
      onClose: onClose,
      onOpenLabs: () => onSettings(.labs),
      settings: settings,
    ),
    .usage => UsagePage(state: state, onClose: onClose),
  };
}
