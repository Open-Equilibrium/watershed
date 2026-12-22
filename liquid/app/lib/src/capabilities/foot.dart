import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'sync.dart';

class CapabilitiesFoot extends StatelessWidget {
  const CapabilitiesFoot({super.key, required this.sync, this.openAgentHosts});

  final CapabilitiesSync sync;
  final VoidCallback? openAgentHosts;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: sync,
    builder: (context, _) {
      final rows = sync.foot;
      if (rows.isEmpty) return const SizedBox.shrink();
      final ws = context.ws;
      return Semantics(
        container: true,
        explicitChildNodes: true,
        label: 'Agent hosts that need attention',
        child: Container(
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: ws.border)),
          ),
          padding: const EdgeInsets.only(top: WsMetrics.space1),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              ExcludeSemantics(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    WsMetrics.space3,
                    WsMetrics.space2,
                    WsMetrics.space3,
                    WsMetrics.space1,
                  ),
                  child: Text(
                    'Agent hosts',
                    style: TextStyle(
                      color: ws.textFaint,
                      fontSize: WsMetrics.fsSmall,
                      fontWeight: WsMetrics.fwSemibold,
                    ),
                  ),
                ),
              ),
              for (final row in rows)
                _FootRow(row: row, onOpen: openAgentHosts),
            ],
          ),
        ),
      );
    },
  );
}

class _FootRow extends StatelessWidget {
  const _FootRow({required this.row, required this.onOpen});

  final FootRow row;
  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final failed = row.kind == FootKind.failed;
    final color = switch (row.kind) {
      FootKind.failed => ws.danger,
      FootKind.asks => ws.warning,
      FootKind.offline || FootKind.none => ws.textMuted,
    };
    final mark = switch (row.kind) {
      FootKind.failed => LucideIcons.circleX,
      FootKind.asks => LucideIcons.triangleAlert,
      FootKind.offline => LucideIcons.clock,
      FootKind.none => null,
    };
    return ChromeButton(
      label: '${row.name}, ${row.text}, open Settings › Agent hosts',
      onPressed: onOpen ?? () {},
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        child: Container(
          constraints: const BoxConstraints(minHeight: 40),
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          decoration: BoxDecoration(
            color: hovered ? ws.hover : null,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(
                row.address == null && row.kind != FootKind.none
                    ? LucideIcons.laptop
                    : LucideIcons.server,
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      row.name,
                      style: TextStyle(
                        color: ws.text,
                        fontSize: WsMetrics.fsCompact,
                        fontWeight: WsMetrics.fwMedium,
                      ),
                    ),
                    Row(
                      spacing: WsMetrics.space1,
                      children: [
                        if (mark case final mark?)
                          Icon(mark, size: 12, color: color),
                        Flexible(
                          child: Text(
                            row.text,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: color,
                              fontSize: WsMetrics.fsSmall,
                              fontWeight: failed ? WsMetrics.fwSemibold : null,
                            ),
                          ),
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
    );
  }
}
