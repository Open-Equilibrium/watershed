import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../browser/browser_history.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class BrowserEmpty extends StatelessWidget {
  const BrowserEmpty({
    super.key,
    required this.history,
    required this.servers,
    required this.onOpen,
  });

  final BrowserHistory history;
  final ValueListenable<List<BridgeLocalServer>> servers;
  final ValueChanged<Uri> onOpen;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([history, servers]),
    builder: (context, _) {
      final recent = history.recent;
      final live = servers.value;
      if (recent.isEmpty && live.isEmpty) return const _Nothing();
      final now = DateTime.now();
      return SingleChildScrollView(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space6,
          vertical: WsMetrics.space8,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 576),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: WsMetrics.space7,
              children: [
                if (recent.isNotEmpty)
                  _Section(
                    icon: LucideIcons.history,
                    title: 'Recently used',
                    rows: [
                      for (final visit in recent)
                        _Row(
                          title: visit.title ?? _label(visit.url),
                          description: [
                            if (visit.title != null) _label(visit.url),
                            formatAgo(visit.at.millisecondsSinceEpoch, now),
                          ].join(' · '),
                          onOpen: () => onOpen(visit.url),
                          removeTooltip:
                              'Remove ${_label(visit.url)} from history',
                          onRemove: () => history.remove(visit.url),
                        ),
                    ],
                  ),
                if (live.isNotEmpty)
                  _Section(
                    icon: LucideIcons.radioTower,
                    title: 'Local servers',
                    footer:
                        'Select a live local server to open it in this '
                        'browser tab.',
                    rows: [
                      for (final server in live)
                        _Row(
                          title: server.process ?? 'Listening',
                          description: '${server.host}:${server.port}',
                          onOpen: () => onOpen(Uri.parse(server.url)),
                        ),
                    ],
                  ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

String _label(Uri url) {
  final path = url.path == '/' ? '' : url.path;
  final query = url.hasQuery ? '?${url.query}' : '';
  final fragment = url.hasFragment ? '#${url.fragment}' : '';
  final host = url.hasPort ? '${url.host}:${url.port}' : url.host;
  return '$host$path$query$fragment';
}

class _Nothing extends StatelessWidget {
  const _Nothing();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Container(
              width: 36,
              height: 36,
              decoration: BoxDecoration(
                color: ws.surface,
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              ),
              child: Icon(LucideIcons.globe, size: 18, color: ws.textMuted),
            ),
            Text(
              'No preview yet',
              style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
            ),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 360),
              child: Text(
                'Type a URL above, or run a dev script. Local servers this '
                'thread starts will show up here automatically.',
                textAlign: TextAlign.center,
                style: TextStyle(color: ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({
    required this.icon,
    required this.title,
    required this.rows,
    this.footer,
  });

  final IconData icon;
  final String title;
  final List<Widget> rows;
  final String? footer;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space4,
      children: [
        Row(
          spacing: WsMetrics.space3,
          children: [
            Icon(icon, size: 16, color: ws.textMuted),
            Text(
              title,
              style: TextStyle(
                color: ws.textMuted,
                fontWeight: WsMetrics.fwMedium,
              ),
            ),
          ],
        ),
        DecoratedBox(
          decoration: BoxDecoration(
            border: Border.all(color: ws.border),
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
            child: Column(
              children: [
                for (final (index, row) in rows.indexed) ...[
                  if (index > 0) Divider(height: 1, color: ws.border),
                  row,
                ],
              ],
            ),
          ),
        ),
        if (footer case final footer?)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
            child: Text(
              footer,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          ),
      ],
    );
  }
}

class _Row extends StatefulWidget {
  const _Row({
    required this.title,
    required this.description,
    required this.onOpen,
    this.removeTooltip,
    this.onRemove,
  });

  final String title;
  final String description;
  final VoidCallback onOpen;
  final String? removeTooltip;
  final VoidCallback? onRemove;

  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final onRemove = widget.onRemove;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Stack(
        alignment: Alignment.centerRight,
        children: [
          Material(
            type: MaterialType.transparency,
            child: InkWell(
              hoverColor: ws.hover,
              highlightColor: Colors.transparent,
              splashColor: Colors.transparent,
              onTap: widget.onOpen,
              child: Padding(
                padding: EdgeInsets.fromLTRB(
                  WsMetrics.space4,
                  WsMetrics.space4,
                  onRemove == null ? WsMetrics.space4 : 40,
                  WsMetrics.space4,
                ),
                child: Row(
                  spacing: WsMetrics.space4,
                  children: [
                    Icon(LucideIcons.globe, size: 16, color: ws.textFaint),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            widget.title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: ws.text,
                              fontWeight: WsMetrics.fwMedium,
                            ),
                          ),
                          Text(
                            widget.description,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: WsMetrics.fsSmall,
                              color: ws.textMuted,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (onRemove != null)
            Padding(
              padding: const EdgeInsets.only(right: WsMetrics.space4),
              child: Opacity(
                opacity: _hovered ? 1 : 0,
                child: LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: widget.removeTooltip!,
                  onPressed: onRemove,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
