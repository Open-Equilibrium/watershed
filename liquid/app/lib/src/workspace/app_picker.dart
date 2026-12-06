import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chooser.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

Future<BridgeAppEntry?> pickApp(
  BuildContext context,
  WorkspaceState state,
) async => (await chooseOne<BridgeAppEntry>(
  context,
  dialogKey: const Key('app picker'),
  searchKey: const Key('app search'),
  search: 'Search Apps',
  none: 'No Apps yet',
  items: state.apps.value,
  label: (app) => app!.name.isEmpty ? untitled : app.name,
  icon: (_) => Icon(
    LucideIcons.appWindow,
    size: WsMetrics.iconSm,
    color: context.ws.textFaint,
  ),
  rowKey: (app) => Key('app ${app!.id}'),
))?.item;
