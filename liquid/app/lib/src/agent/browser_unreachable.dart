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
  });

  final Uri url;
  final BrowserFailure failure;
  final VoidCallback onReload;

  @override
  State<BrowserUnreachable> createState() => _BrowserUnreachableState();
}

class _BrowserUnreachableState extends State<BrowserUnreachable> {
  var _details = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted, height: 1.5);
    final host = widget.url.host.isEmpty
        ? widget.url.toString()
        : widget.url.hasPort
        ? '${widget.url.host}:${widget.url.port}'
        : widget.url.host;
    return ColoredBox(
      color: ws.canvas,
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
                Icon(LucideIcons.globeOff, size: 48, color: ws.textFaint),
                const SizedBox(height: WsMetrics.space7),
                Text(
                  'This site can’t be reached',
                  style: TextStyle(
                    fontSize: WsMetrics.fsH2,
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
                const SizedBox(height: WsMetrics.space4),
                Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: host,
                        style: TextStyle(
                          color: ws.text,
                          fontWeight: WsMetrics.fwSemibold,
                        ),
                      ),
                      TextSpan(text: ': ${widget.failure.reason}.'),
                    ],
                  ),
                  style: muted,
                ),
                if (_details)
                  Container(
                    margin: const EdgeInsets.only(top: WsMetrics.space7),
                    padding: const EdgeInsets.all(WsMetrics.space4),
                    decoration: BoxDecoration(
                      color: ws.surface,
                      border: Border.all(color: ws.border),
                      borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                    ),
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
                        for (final hint in const [
                          'Checking your connection',
                          'Confirming the dev server is running',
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
                const SizedBox(height: WsMetrics.space8),
                Row(
                  children: [
                    SecondaryButton(
                      label: _details ? 'Hide details' : 'Details',
                      onPressed: () => setState(() => _details = !_details),
                    ),
                    const Spacer(),
                    PrimaryButton(label: 'Reload', onPressed: widget.onReload),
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
