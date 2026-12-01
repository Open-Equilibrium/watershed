import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_connections.dart';
import 'app_kit.dart';
import 'app_view.dart';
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
  late final AppView _app;

  @override
  void initState() {
    super.initState();
    widget.views.blockRows[widget.view.id] = _rows;
    _app = AppView(
      widget.views.state.workspace,
      page: widget.views.page,
      block: widget.view.block,
      refused: widget.views.state.report,
    )..open();
  }

  @override
  void dispose() {
    _app.dispose();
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
    MenuRow(
      key: const Key('app open page'),
      icon: LucideIcons.fileText,
      label: 'Open as page',
      onTap: () => widget.views.state.open.value = OpenPage.app(
        widget.views.page,
        widget.view.block,
        widget.view.title,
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
            Icon(
              LucideIcons.appWindow,
              size: WsMetrics.iconMd,
              color: ws.textMuted,
            ),
            const SizedBox(width: WsMetrics.space2),
            Flexible(
              child: Text(
                title.isEmpty ? 'App' : title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            const Spacer(),
            MenuButton<void>(
              key: Key('app more ${widget.view.id}'),
              icon: LucideIcons.ellipsis,
              tooltip: 'More actions',
              width: 170,
              entries: (_) => _rows(),
            ),
          ],
        ),
        ListenableBuilder(listenable: _app, builder: (_, _) => _body()),
      ],
    );
  }

  Widget _body() {
    final tree = _app.tree;
    if (tree != null) return AppKit(node: tree, send: _app.send);
    if (_app.error case final error?) return AppErrorView(message: error);
    return const LoadingRow();
  }
}
