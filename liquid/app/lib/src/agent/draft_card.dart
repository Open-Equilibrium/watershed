import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../workspace/app_draft.dart';
import '../workspace/workspace_state.dart';

class DraftCard extends StatelessWidget {
  const DraftCard({
    super.key,
    required this.workspace,
    required this.app,
    required this.draft,
    required this.next,
  });

  final WorkspaceState workspace;
  final BridgeAppEntry app;
  final BridgeAppDraft draft;
  final int next;

  @override
  Widget build(BuildContext context) => AppDraftRow(
    title: 'Draft of ${app.name}',
    draft: draft,
    next: next,
    onReview: () => workspace.open.value = OpenPage.app(
      app.page,
      app.id,
      app.name,
      review: true,
    ),
    onDiscard: () => unawaited(
      discardDraft(context, workspace, page: app.page, block: app.id),
    ),
    onApply: () => unawaited(
      applyDraft(
        context,
        workspace,
        page: app.page,
        block: app.id,
        draft: draft,
        version: next,
      ),
    ),
  );
}
