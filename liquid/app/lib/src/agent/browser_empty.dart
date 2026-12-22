import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../browser/browser_history.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_address_text.dart';
import 'page_notice.dart';

class BrowserEmpty extends StatelessWidget {
  const BrowserEmpty({
    super.key,
    required this.history,
    required this.profile,
    required this.servers,
    required this.onOpen,
  });

  final BrowserHistory history;
  final String profile;
  final ValueListenable<List<BridgeLocalServer>> servers;
  final ValueChanged<Uri> onOpen;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([history, servers]),
    builder: (context, _) {
      final recent = history.recent(profile);
      final live = servers.value;
      if (recent.isEmpty && live.isEmpty) {
        return const TitledNotice(
          icon: LucideIcons.globe,
          title: 'No preview yet',
          detail:
              'Type a URL above, or run a dev script. Local servers this '
              'thread starts will show up here automatically.',
        );
      }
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
                          title: visit.title,
                          address: _label(visit.url),
                          note: formatAgo(visit.at.millisecondsSinceEpoch, now),
                          onOpen: () => onOpen(visit.url),
                          removeTooltip:
                              'Remove ${_label(visit.url)} from history',
                          onRemove: () => history.remove(visit),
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
                          address: '${server.host}:${server.port}',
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
          decoration: roundedBox(null, border: ws.border),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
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
            child: Text(footer, style: smallStyle(ws.textMuted)),
          ),
      ],
    );
  }
}

class _Row extends StatefulWidget {
  const _Row({
    required this.title,
    required this.address,
    required this.onOpen,
    this.note,
    this.removeTooltip,
    this.onRemove,
  });

  final String? title;
  final String address;
  final String? note;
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
    final strong = TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium);
    final weak = smallStyle(ws.textMuted);
    final note = widget.note;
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
                          if (widget.title case final title?)
                            Text(
                              title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: strong,
                            )
                          else
                            BrowserAddressText(widget.address, style: strong),
                          if (widget.title != null || note != null)
                            Row(
                              children: [
                                if (widget.title != null)
                                  Flexible(
                                    child: BrowserAddressText(
                                      widget.address,
                                      style: weak,
                                    ),
                                  ),
                                if (note != null)
                                  Text(
                                    widget.title == null ? note : ' · $note',
                                    style: weak,
                                  ),
                              ],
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
