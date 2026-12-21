import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/app_kit.dart';
import '../workspace/app_view.dart';
import '../workspace/explorer.dart' show untitled;
import '../workspace/follow.dart';
import '../workspace/workspace_state.dart';

class AppEmbed extends StatelessWidget {
  const AppEmbed({
    super.key,
    required this.state,
    required this.page,
    required this.block,
    required this.link,
  });

  final WorkspaceState state;
  final String page;
  final String block;
  final Widget link;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.apps,
    builder: (context, apps, _) {
      final app = apps
          .where((app) => app.id == block && app.page == page)
          .firstOrNull;
      if (app == null) return link;
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
        child: _LiveApp(key: ValueKey(block), state: state, app: app),
      );
    },
  );
}

class _LiveApp extends StatefulWidget {
  const _LiveApp({super.key, required this.state, required this.app});

  final WorkspaceState state;
  final BridgeAppEntry app;

  @override
  State<_LiveApp> createState() => _LiveAppState();
}

class _LiveAppState extends State<_LiveApp> {
  late final _view = AppView(
    widget.state.workspace,
    page: widget.app.page,
    block: widget.app.id,
    refused: widget.state.report,
  )..open();
  late final StreamSubscription<BridgeChange> _changes;
  bool _draft = false;

  @override
  void initState() {
    super.initState();
    _changes = follow(
      widget.state.workspace,
      BridgeResource(kind: BridgeResourceKind.app, block: widget.app.id),
    ).listen((_) => unawaited(_read()));
  }

  Future<void> _read() async {
    try {
      final summary = await widget.state.appSummary(widget.app, fresh: true);
      if (mounted) setState(() => _draft = summary.draft != null);
    } on Object {
      return;
    }
  }

  @override
  void dispose() {
    unawaited(_changes.cancel());
    _view.dispose();
    super.dispose();
  }

  String? get _pageTitle {
    for (final area in widget.state.areas.value) {
      for (final page in widget.state.pages(area.id).value) {
        if (page.id == widget.app.page) {
          return page.title.isEmpty ? untitled : page.title;
        }
      }
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final app = widget.app;
    return Container(
      key: ValueKey('app embed ${app.id}'),
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space3,
              WsMetrics.space1,
              WsMetrics.space1,
              WsMetrics.space1,
            ),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: ws.border)),
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(LucideIcons.appWindow, size: 14, color: ws.textMuted),
                Expanded(
                  child: ListenableBuilder(
                    listenable: widget.state.pagesChanged,
                    builder: (context, _) => Row(
                      spacing: WsMetrics.space2,
                      children: [
                        Flexible(
                          child: Text(
                            app.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontWeight: FontWeight.w600),
                          ),
                        ),
                        if (_pageTitle case final title?)
                          Flexible(
                            child: Text(
                              '· $title',
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(color: ws.textMuted),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
                if (_draft)
                  Text(
                    'Draft to review',
                    key: ValueKey('app embed draft ${app.id}'),
                    style: TextStyle(color: ws.accent),
                  ),
                SecondaryButton(
                  key: ValueKey('app embed open ${app.id}'),
                  label: _draft ? 'Review' : 'Open',
                  onPressed: () => widget.state.open.value = OpenPage.app(
                    app.page,
                    app.id,
                    app.name,
                    review: _draft,
                  ),
                ),
              ],
            ),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 360),
            child: ClipRect(
              child: SingleChildScrollView(
                physics: const NeverScrollableScrollPhysics(),
                padding: const EdgeInsets.all(WsMetrics.space4),
                child: ExcludeFocus(
                  child: IgnorePointer(
                    child: ListenableBuilder(
                      listenable: _view,
                      builder: (_, _) => switch ((_view.tree, _view.error)) {
                        (final tree?, _) => AppKit(node: tree, send: (_, _) {}),
                        (_, final error?) => AppErrorView(message: error),
                        _ => const LoadingRow(),
                      },
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
