import 'package:flutter/widgets.dart';

import '../rust/api/workspace.dart';
import '../theme/icons.dart';

IconData blockKindIcon(BridgeBlockKind kind) => switch (kind) {
  .database => LucideIcons.table,
  .code => LucideIcons.code,
  .media => LucideIcons.image,
  .whiteboard => LucideIcons.presentation,
  .chart => LucideIcons.barChart3,
  .calculation => LucideIcons.calculator,
  .conversation => LucideIcons.messagesSquare,
  _ => LucideIcons.puzzle,
};

String blockKindName(BridgeBlockKind kind) => switch (kind) {
  .section => 'Text',
  .database => 'Table',
  .code => 'Code',
  .media => 'Media',
  .whiteboard => 'Whiteboard',
  .calculation => 'Calculation',
  .chart => 'Chart',
  .math => 'Math',
  .app => 'App',
  .conversation => 'Conversation',
  _ => 'Block',
};
