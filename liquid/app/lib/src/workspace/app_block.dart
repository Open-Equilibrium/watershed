import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_connections.dart';
import 'app_draft.dart';
import 'app_error.dart';
import 'app_view.dart';
import 'css/css_view.dart';
import 'page_views.dart';
import 'follow.dart';
import 'workspace_state.dart';
import '../owns.dart';

class const AppBlock({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  final List<HostAgent> agents = const [],
}) extends StatefulWidget {
  @override
  State<AppBlock> createState() => _AppBlockState();
}

class _AppBlockState() extends State<AppBlock> with Owns {
  late final AppView _app;
  BridgeApp? _summary;
  bool _lastView = false;

  AppEntry get _entry => AppEntry(
    id: widget.view.block,
    page: widget.views.page,
    name: widget.view.title,
  );

  @override
  void initState() {
    super.initState();
    widget.views.blockRows[widget.view.id] = _rows;
    _app = own(
      AppView(
        widget.views.state.workspace,
        page: widget.views.page,
        block: widget.view.block,
        refused: widget.views.state.report,
        openRow: (href) =>
            unawaited(widget.views.state.openAppRow(_entry, href)),
        recent: widget.views.recentApps,
      )..open(),
    );
    own(
      follow(
        widget.views.state.workspace,
        BridgeResource(kind: .app, block: widget.view.block),
      ).skip(1).listen((_) => unawaited(_load())),
    );
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final (summary, lastView) = await widget.views.state.appViewSummary(
        widget.views.page,
        widget.view,
      );
      if (mounted) {
        setState(() {
          _summary = summary;
          _lastView = lastView;
        });
      }
    } on Object {
      return;
    }
  }

  @override
  void dispose() {
    if (widget.views.blockRows[widget.view.id] == _rows) {
      widget.views.blockRows.remove(widget.view.id);
    }
    super.dispose();
  }

  void _open({bool review = false}) {
    final AppEntry(:page, :id, :name) = _entry;
    widget.views.state.open.value = .app(page, id, name, review: review);
  }

  List<MenuEntry> _rows() => [
    MenuRow(
      key: const Key('app connections'),
      icon: LucideIcons.link,
      label: 'Connections…',
      onTap: () =>
          unawaited(showAppConnections(context, widget.views.state, _entry)),
    ),
    MenuRow(
      key: const Key('app open page'),
      icon: LucideIcons.fileText,
      label: 'Open as page',
      onTap: _open,
    ),
    const MenuDivider(),
    MenuRow(
      icon: LucideIcons.trash,
      label: _lastView ? 'Move to Trash' : 'Delete',
      danger: true,
      onTap: () => unawaited(
        widget.views
            .write(
              mutation(
                .removeView,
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
    final summary = _summary;
    final draft = summary?.draft;
    final versions = summary?.versions ?? const <BridgeAppVersion>[];
    final inUse = versions.where((version) => version.inUse).firstOrNull;
    final next = nextAppVersion(versions);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Row(
          children: [
            Icon(
              LucideIcons.appWindow,
              size: WsMetrics.iconMd,
              color: ws.textMuted,
            ),
            const SizedBox(width: WsMetrics.space2),
            Flexible(child: OneLine(title.isEmpty ? 'App' : title, null)),
            if (inUse case final version?)
              Padding(
                padding: const .only(left: WsMetrics.space2),
                child: Text(
                  'v${version.number}',
                  style: TextStyle(color: ws.textMuted),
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
        if (draft != null)
          Padding(
            padding: const .symmetric(vertical: WsMetrics.space2),
            child: AppDraftRow(
              state: widget.views.state,
              agents: widget.agents,
              page: widget.views.page,
              block: widget.view.block,
              draft: draft,
              next: next,
              onReview: () => _open(review: true),
              onChanged: () => unawaited(_load()),
            ),
          ),
        ListenableBuilder(listenable: _app, builder: (_, _) => _body()),
      ],
    );
  }

  Widget _body() {
    if (_app.error case final error?) {
      return AppErrorView(message: error, onAgain: _app.startAgain);
    }
    return CssView(app: _app, loading: const LoadingRow());
  }
}
