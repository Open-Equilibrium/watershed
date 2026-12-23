import 'package:flutter/material.dart';

import '../browser/browser_failure.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const BrowserUnreachable({
  super.key,
  required final Uri url,
  required final BrowserFailure failure,
  required final VoidCallback onReload,
  final ({String label, String hint, VoidCallback run})? move,
}) extends StatefulWidget {
  @override
  State<BrowserUnreachable> createState() => _BrowserUnreachableState();
}

class _BrowserUnreachableState() extends State<BrowserUnreachable> {
  var _details = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted, height: 1.5);
    return _FailurePage(
      title: 'This site can’t be reached',
      text: [
        _strong(ws, _hostOf(widget.url)),
        TextSpan(text: ': ${widget.failure.reason}.'),
      ],
      body: [
        if (_details)
          Container(
            margin: const .only(top: WsMetrics.space7),
            padding: const .all(WsMetrics.space4),
            decoration: roundedBox(ws.surface, border: ws.border),
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Text(
                  'Try:',
                  style: TextStyle(
                    color: ws.text,
                    fontWeight: WsMetrics.fwMedium,
                  ),
                ),
                for (final hint in [
                  'Checking your connection',
                  'Confirming the dev server is running',
                  ?widget.move?.hint,
                  'Checking the proxy and the firewall',
                ])
                  Row(
                    crossAxisAlignment: .start,
                    spacing: WsMetrics.space3,
                    children: [
                      Text('•', style: muted),
                      Expanded(child: Text(hint, style: muted)),
                    ],
                  ),
              ],
            ),
          ),
        const SizedBox(height: WsMetrics.space8),
        Text(
          widget.failure.name,
          style: TextStyle(
            fontSize: WsMetrics.fsCaption,
            letterSpacing: 0.5,
            color: ws.textFaint,
          ),
        ),
      ],
      leading: SecondaryButton(
        label: _details ? 'Hide details' : 'Details',
        onPressed: () => setState(() => _details = !_details),
      ),
      actions: [
        if (widget.move case final move?)
          SecondaryButton(label: move.label, onPressed: move.run),
        PrimaryButton(label: 'Reload', onPressed: widget.onReload),
      ],
    );
  }
}

String _hostOf(Uri url) => url.host.isEmpty
    ? url.toString()
    : url.hasPort
    ? '${url.host}:${url.port}'
    : url.host;

TextSpan _strong(WsPalette ws, String text) => TextSpan(
  text: text,
  style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwSemibold),
);

class const BrowserWaiting({
  super.key,
  required final Uri url,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _FailurePage(
    icon: LucideIcons.globe,
    title: 'Open this page?',
    text: [
      _strong(context.ws, _hostOf(url)),
      const TextSpan(
        text:
            ' runs on the agent host. Liquid connects to it when you open it.',
      ),
    ],
    actions: [PrimaryButton(label: 'Open', onPressed: onOpen)],
  );
}

class const BrowserFileNotShown({
  super.key,
  required final Uri url,
  required final String name,
  required final VoidCallback? onOpen,
  required final VoidCallback? onDownload,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _FailurePage(
    title: 'This file can’t be shown here',
    text: [
      _strong(context.ws, name),
      TextSpan(text: ' from ${_hostOf(url)} was downloaded instead.'),
    ],
    actions: [
      if (onOpen != null)
        SecondaryButton(label: 'Open in browser', onPressed: onOpen),
      PrimaryButton(
        label: 'Download',
        disabledReason: 'Saving…',
        onPressed: onDownload,
      ),
    ],
  );
}

class const _FailurePage({
  final IconData icon = LucideIcons.globeOff,
  required final String title,
  required final List<TextSpan> text,
  final List<Widget> body = const [],
  final Widget? leading,
  required final List<Widget> actions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ColoredBox(
      color: ws.card,
      child: SingleChildScrollView(
        padding: const .symmetric(
          horizontal: WsMetrics.space8,
          vertical: WsMetrics.space8 * 1.5,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 576),
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Icon(icon, size: 48, color: ws.textFaint),
                const SizedBox(height: WsMetrics.space7),
                Text(
                  title,
                  style: TextStyle(
                    fontSize: WsMetrics.fsH2,
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
                const SizedBox(height: WsMetrics.space4),
                Text.rich(
                  TextSpan(children: text),
                  style: TextStyle(color: ws.textMuted, height: 1.5),
                ),
                ...body,
                const SizedBox(height: WsMetrics.space8),
                Row(
                  spacing: WsMetrics.space2,
                  children: [
                    ?leading,
                    Expanded(
                      child: Wrap(
                        alignment: .end,
                        spacing: WsMetrics.space2,
                        runSpacing: WsMetrics.space2,
                        children: actions,
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
