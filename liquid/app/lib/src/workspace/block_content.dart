import 'package:flutter/widgets.dart';

import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import 'app_block.dart';
import 'calculation_block.dart';
import 'block_handle.dart' show BlockPlaceholder;
import 'chart_block.dart';
import 'code_block.dart';
import 'conversation_reference.dart';
import 'math_block.dart';
import 'media_block.dart';
import 'page_views.dart';
import 'table_block.dart';
import 'whiteboard_block.dart';

typedef ConversationBuilder = Widget Function(PageViews views, BridgeView view);

class const BlockContent({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final int index,
  required final List<HostAgent> agents,
  final bool version = false,
  final ConversationBuilder? conversation,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (view.kind) {
    .database => TableBlock(
      key: ValueKey(view.tables.isEmpty ? view.block : view.tables.join(' ')),
      views: views,
      view: view,
    ),
    .code => CodeBlock(
      key: views.keyFor(view.id),
      views: views,
      view: view,
      index: index,
    ),
    .media => MediaBlock(views: views, view: view, readsFiles: !version),
    .whiteboard => WhiteboardBlock(views: views, view: view),
    .calculation => CalculationBlock(views: views, view: view),
    .chart => ChartBlock(views: views, view: view),
    .math => MathBlock(key: views.keyFor(view.id), views: views, view: view),
    .app => AppBlock(views: views, view: view, agents: agents),
    .conversation =>
      (version ? null : conversation)?.call(views, view) ??
          ConversationReference(views: views, view: view),
    _ => BlockPlaceholder(kind: view.kindName),
  };
}
