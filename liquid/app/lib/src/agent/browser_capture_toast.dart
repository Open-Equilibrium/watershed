import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class BrowserCaptureToast extends StatefulWidget {
  const BrowserCaptureToast({
    super.key,
    required this.path,
    required this.onAttach,
    required this.onReveal,
    required this.onClose,
  });

  final String path;
  final VoidCallback? onAttach;
  final VoidCallback? onReveal;
  final VoidCallback onClose;

  @override
  State<BrowserCaptureToast> createState() => _BrowserCaptureToastState();
}

class _BrowserCaptureToastState extends State<BrowserCaptureToast> {
  var _copied = false;

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.path));
    if (mounted) setState(() => _copied = true);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InputCard(
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.check, size: 16, color: ws.success),
          Text(
            'Screenshot saved',
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
          ),
          if (widget.onAttach case final attach?)
            PrimaryButton(label: 'Attach to chat', onPressed: attach),
          SecondaryButton(
            label: _copied ? 'Copied!' : 'Copy path',
            onPressed: _copied ? null : () => unawaited(_copy()),
            disabledReason: 'The path is on the clipboard.',
          ),
          if (widget.onReveal case final reveal?)
            SecondaryButton(label: 'Reveal in Finder', onPressed: reveal),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }
}
