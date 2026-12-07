import 'package:flutter/material.dart';

import '../session/session_state.dart';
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
  });

  final AgentPage page;
  final SessionState state;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) => switch (page) {
    AgentPage.pullRequests => PullRequestsPage(state: state, onClose: onClose),
    AgentPage.issues => IssuesPage(state: state, onClose: onClose),
    AgentPage.workflows => WorkflowsPage(state: state, onClose: onClose),
    AgentPage.usage => UsagePage(state: state, onClose: onClose),
  };
}
