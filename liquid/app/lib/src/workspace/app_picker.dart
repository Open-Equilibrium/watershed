import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chooser.dart';
import 'explorer.dart' show untitled;
import 'section/section_links.dart' show pageLink;
import 'workspace_state.dart';

Future<BridgeAppEntry?> pickApp(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  Object? request,
}) async {
  final choice = await chooseOne<BridgeAppEntry>(
    context,
    dialogKey: const Key('app picker'),
    searchKey: const Key('app search'),
    search: 'Search Apps',
    none: 'No Apps yet',
    items: state.apps.value,
    withNew: state.askLiquid != null,
    request: request,
    label: (app) => app == null
        ? 'New App…'
        : app.name.isEmpty
        ? untitled
        : app.name,
    icon: (app) => Icon(
      app == null ? LucideIcons.plus : LucideIcons.appWindow,
      size: WsMetrics.iconSm,
      color: context.ws.textFaint,
    ),
    rowKey: (app) => app == null ? const Key('new app') : Key('app ${app.id}'),
  );
  final app = choice?.item;
  if (choice != null && app == null) {
    final title = state.titleOf(page).replaceAll(RegExp(r'[\[\]]'), '');
    state.askLiquid?.call(
      '[${title.isEmpty ? untitled : title}]'
      '($pageLink$page) Build an App here: ',
    );
  }
  return app;
}
