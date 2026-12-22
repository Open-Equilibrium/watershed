import 'package:flutter/material.dart';

import '../browser/browser_failure.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class BrowserUnreachable extends StatefulWidget {
  const BrowserUnreachable({
    super.key,
    required this.url,
    required this.failure,
    required this.onReload,
    this.move,
  });

  final Uri url;
  final BrowserFailure failure;
  final VoidCallback onReload;
  final ({String label, String hint, VoidCallback run})? move;

  @override
  State<BrowserUnreachable> createState() => _BrowserUnreachableState();
}

class _BrowserUnreachableState extends State<BrowserUnreachable> {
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
            margin: const EdgeInsets.only(top: WsMetrics.space7),
            padding: const EdgeInsets.all(WsMetrics.space4),
            decoration: roundedBox(ws.surface, border: ws.border),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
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
                    crossAxisAlignment: CrossAxisAlignment.start,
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

class BrowserWaiting extends StatelessWidget {
  const BrowserWaiting({super.key, required this.url, required this.onOpen});

  final Uri url;
  final VoidCallback onOpen;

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

class BrowserFileNotShown extends StatelessWidget {
  const BrowserFileNotShown({
    super.key,
    required this.url,
    required this.name,
    required this.onOpen,
    required this.onDownload,
  });

  final Uri url;
  final String name;
  final VoidCallback? onOpen;
  final VoidCallback? onDownload;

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

class _FailurePage extends StatelessWidget {
  const _FailurePage({
    this.icon = LucideIcons.globeOff,
    required this.title,
    required this.text,
    this.body = const [],
    this.leading,
    required this.actions,
  });

  final IconData icon;
  final String title;
  final List<TextSpan> text;
  final List<Widget> body;
  final Widget? leading;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ColoredBox(
      color: ws.card,
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space8,
          vertical: WsMetrics.space8 * 1.5,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 576),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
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
                        alignment: WrapAlignment.end,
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
