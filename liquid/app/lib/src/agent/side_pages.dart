import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../diff/diff_settings.dart';
import '../session/session_state.dart';
import '../settings_page.dart';
import 'issues_page.dart';
import 'pull_requests_page.dart';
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
  final DiffSettingsController? diffSettings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (page) {
    .pullRequests => PullRequestsPage(
      state: state,
      onClose: onClose,
      diffSettings: diffSettings,
    ),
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
