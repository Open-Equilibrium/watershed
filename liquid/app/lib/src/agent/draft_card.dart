import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart';
import '../workspace/app_draft.dart';
import '../workspace/workspace_state.dart';

class const DraftCard({
  super.key,
  required final WorkspaceState workspace,
  required final AppEntry app,
  required final BridgeAppDraft draft,
  required final int next,
  required final List<HostAgent> agents,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AppDraftRow(
    title: 'Draft of ${app.name}',
    state: workspace,
    agents: agents,
    page: app.page,
    block: app.id,
    draft: draft,
    next: next,
    onReview: () =>
        workspace.open.value = .app(app.page, app.id, app.name, review: true),
  );
}
