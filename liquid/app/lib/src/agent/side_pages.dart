import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../diff/diff_settings.dart';
import '../session/session_state.dart';
import '../settings_page.dart';
import 'issues_page.dart';
import 'pull_requests_page.dart';
import 'usage_page.dart';
import 'workflows_page.dart';

enum AgentPage { pullRequests, issues, usage, workflows }

class SidePage extends StatelessWidget {
  const SidePage({
    super.key,
    required this.page,
    required this.state,
    required this.onClose,
    required this.onSettings,
    required this.settings,
    this.diffSettings,
  });

  final AgentPage page;
  final SessionState state;
  final VoidCallback onClose;
  final ValueChanged<SettingsSection> onSettings;
  final ValueListenable<SettingsSection?> settings;
  final DiffSettingsController? diffSettings;

  @override
  Widget build(BuildContext context) => switch (page) {
    AgentPage.pullRequests => PullRequestsPage(
      state: state,
      onClose: onClose,
      diffSettings: diffSettings,
    ),
    AgentPage.issues => IssuesPage(state: state, onClose: onClose),
    AgentPage.workflows => WorkflowsPage(
      state: state,
      onClose: onClose,
      onOpenLabs: () => onSettings(SettingsSection.labs),
      settings: settings,
    ),
    AgentPage.usage => UsagePage(state: state, onClose: onClose),
  };
}
