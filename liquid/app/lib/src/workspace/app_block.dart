import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_connections.dart';
import 'block_handle.dart';
import 'page_views.dart';
import 'workspace_state.dart';

class AppBlock extends StatefulWidget {
  const AppBlock({super.key, required this.views, required this.view});

  final PageViews views;
  final BridgeView view;

  @override
  State<AppBlock> createState() => _AppBlockState();
}

class _AppBlockState extends State<AppBlock> {
  @override
  void initState() {
    super.initState();
    widget.views.blockRows[widget.view.id] = _rows;
  }

  @override
  void dispose() {
    if (widget.views.blockRows[widget.view.id] == _rows) {
      widget.views.blockRows.remove(widget.view.id);
    }
    super.dispose();
  }

  List<MenuEntry> _rows() => [
    MenuRow(
      key: const Key('app connections'),
      icon: LucideIcons.link,
      label: 'Connections…',
      onTap: () => unawaited(
        showAppConnections(
          context,
          widget.views.state,
          BridgeAppEntry(
            id: widget.view.block,
            page: widget.views.page,
            name: widget.view.title,
          ),
        ),
      ),
    ),
    const MenuDivider(),
    MenuRow(
      icon: LucideIcons.trash,
      label: 'Delete',
      danger: true,
      onTap: () => unawaited(
        widget.views
            .write(
              mutation(
                BridgeMutationKind.removeView,
                page: widget.views.page,
                view: widget.view.id,
              ),
              [widget.view.block],
            )
            .then<void>((_) {}, onError: (Object _) {}),
      ),
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title = widget.view.title;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Icon(LucideIcons.appWindow, size: 16, color: ws.textMuted),
            const SizedBox(width: WsMetrics.space2),
            Flexible(
              child: Text(
                title.isEmpty ? 'App' : title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ],
        ),
        const BlockPlaceholder(text: 'App', icon: LucideIcons.appWindow),
      ],
    );
  }
}
