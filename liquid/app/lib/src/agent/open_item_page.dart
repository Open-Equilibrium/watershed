import 'package:flutter/material.dart';

import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../workspace/app_page.dart';
import '../rust/api/workspace.dart';
import '../workspace/page_view.dart';
import '../workspace/page_views.dart';
import '../workspace/repository_list.dart';
import '../workspace/source_place.dart';
import '../workspace/repository_source_actions.dart';
import '../workspace/row_page.dart';
import '../workspace/source_page.dart';
import '../workspace/table_page.dart';
import '../workspace/workspace_state.dart';
import 'conversation_block.dart';
import 'conversation_blocks.dart';

class const OpenItemPage({
  super.key,
  required final OpenPage? open,
  required final WorkspaceState? workspace,
  required final SessionState? sessions,
  final ConversationBlocks? conversations,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final open = this.open;
    final workspace = this.workspace;
    if (open == null || workspace == null) return const SizedBox.shrink();
    final agents = sessions?.agents.list.value ?? const <HostAgent>[];
    if (open.table case final table?) {
      return TablePage(
        key: ValueKey((table, open.row)),
        filter: open.filter,
        state: workspace,
        table: table,
        row: open.row,
        rowReveal: open.rowReveal,
      );
    }
    if (open.app case final app?) {
      return AppPage(
        key: ValueKey((open.page, app, open.review ? open : null)),
        state: workspace,
        agents: agents,
        page: open.page,
        block: app,
        title: open.title,
        review: open.review,
      );
    }
    if (open.list case final list?) {
      return RepositoryListPage(
        key: ValueKey((open.source, list)),
        open: open,
        place: () => SourcePlace(
          state: workspace,
          open: open,
          session: sessions!,
          onChangeRepository: () => changeRepositoryOf(
            context,
            sessions: sessions!,
            workspace: workspace,
            open: open,
          ),
          onRemoveSource: () =>
              removeRepositorySource(context, workspace, open),
        ),
      );
    }
    if (open.source case final source?) {
      return SourcePage(
        key: ValueKey((source, open.inside)),
        state: workspace,
        open: open,
      );
    }
    final conversation = switch (conversations) {
      final conversations? =>
        (PageViews views, BridgeView view) => ConversationBlock(
          key: ValueKey(view.id),
          views: views,
          view: view,
          conversations: conversations,
        ),
      null => null,
    };
    if (open.rowOf != null) {
      return RowPage(
        key: ValueKey('row ${open.page}'),
        state: workspace,
        open: open,
        agents: agents,
        conversation: conversation,
      );
    }
    return WorkspacePage(
      key: ValueKey(open.page),
      state: workspace,
      open: open,
      agents: agents,
      sessions: sessions,
      conversation: conversation,
    );
  }
}
