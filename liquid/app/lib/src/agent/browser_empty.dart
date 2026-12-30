import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_address_text.dart';
import 'page_notice.dart';

class const BrowserEmpty({
  super.key,
  required final ValueListenable<List<LocalServer>> servers,
  required final ValueChanged<Uri> onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: servers,
    builder: (context, live, _) {
      if (live.isEmpty) {
        return const TitledNotice(
          icon: LucideIcons.globe,
          title: 'No preview yet',
          detail:
              'Type a URL above, or run a dev script. Local servers this '
              'thread starts will show up here automatically.',
        );
      }
      return SingleChildScrollView(
        padding: const .symmetric(
          horizontal: WsMetrics.space6,
          vertical: WsMetrics.space8,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 576),
            child: _Section(
              icon: LucideIcons.radioTower,
              title: 'Local servers',
              footer:
                  'Select a live local server to open it in this browser tab.',
              rows: [
                for (final server in live)
                  _Row(
                    title: server.process ?? 'Listening',
                    address: '${server.host}:${server.port}',
                    onOpen: () => onOpen(Uri.parse(server.url)),
                  ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

class const _Section({
  required final IconData icon,
  required final String title,
  required final List<Widget> rows,
  final String? footer,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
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
            borderRadius: .circular(WsMetrics.radius),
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
            padding: const .symmetric(horizontal: WsMetrics.space1),
            child: Text(footer, style: smallStyle(ws.textMuted)),
          ),
      ],
    );
  }
}

class const _Row({
  required final String title,
  required final String address,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: InkButton(
        hoverColor: ws.hover,
        highlightColor: Colors.transparent,
        splashColor: Colors.transparent,
        onTap: onOpen,
        child: Padding(
          padding: const .all(WsMetrics.space4),
          child: Row(
            spacing: WsMetrics.space4,
            children: [
              Icon(LucideIcons.globe, size: 16, color: ws.textFaint),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    OneLine(
                      title,
                      TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
                    ),
                    BrowserAddressText(
                      address,
                      style: smallStyle(ws.textMuted),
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
