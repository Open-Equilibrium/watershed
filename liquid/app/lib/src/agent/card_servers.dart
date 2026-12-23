import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';
import 'session_menus.dart';

class const ServersSection({
  super.key,
  required final SessionState state,
  required final List<BridgeLocalServer> servers,
  required final bool divided,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      const CardHeading(title: 'Servers'),
      PagedRows(
        initial: 4,
        collapsible: true,
        rows: [
          for (final server in servers)
            _ServerRow(state: state, server: server),
        ],
      ),
    ],
  );
}

class const _ServerRow({
  required final SessionState state,
  required final BridgeLocalServer server,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final who = server.terminal ? 'Terminal' : 'Agent';
    final process = server.process;
    final pid = server.pid;
    return Tooltip(
      message: 'Open in your browser',
      child: CardRow(
        onTap: () => unawaited(openInBrowser(state, server.url)),
        children: [
          Icon(LucideIcons.globe, size: 16, color: ws.textFaint),
          Flexible(
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .start,
              children: [
                Text(
                  '${server.host}:${server.port}',
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: const TextStyle(height: 1.2),
                ),
                Text(
                  process == null ? who : '$who · $process',
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCaption,
                    fontWeight: WsMetrics.fwRegular,
                    height: 1.2,
                    color: ws.textMuted,
                  ),
                ),
              ],
            ),
          ),
          if (pid != null)
            LiquidIconButton(
              icon: LucideIcons.square,
              tooltip: 'Stop server',
              semanticsLabel: 'Stop localhost:${server.port}',
              onPressed: () => unawaited(thread.stopServer(pid, server.port)),
            ),
        ],
      ),
    );
  }
}
