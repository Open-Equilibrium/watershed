import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../session/agents_state.dart';
import '../workspace/app_draft.dart';
import '../workspace/workspace_state.dart';

class DraftCard extends StatelessWidget {
  const DraftCard({
    super.key,
    required this.workspace,
    required this.app,
    required this.draft,
    required this.next,
    required this.agents,
  });

  final WorkspaceState workspace;
  final BridgeAppEntry app;
  final BridgeAppDraft draft;
  final int next;
  final List<HostAgent> agents;

  @override
  Widget build(BuildContext context) => AppDraftRow(
    title: 'Draft of ${app.name}',
    state: workspace,
    agents: agents,
    page: app.page,
    block: app.id,
    draft: draft,
    next: next,
    onReview: () => workspace.open.value = OpenPage.app(
      app.page,
      app.id,
      app.name,
      review: true,
    ),
  );
}
