import 'dart:async';

import 'package:flutter/material.dart';

import '../browser/browser_engine.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String zoomPercent(double zoom) => '${(zoom * 100).round()}%';

class ZoomIndicator extends StatefulWidget {
  const ZoomIndicator({super.key, required this.zoom});

  final double zoom;

  @override
  State<ZoomIndicator> createState() => _ZoomIndicatorState();
}

class _ZoomIndicatorState extends State<ZoomIndicator> {
  Timer? _hide;
  var _shown = false;

  @override
  void didUpdateWidget(ZoomIndicator old) {
    super.didUpdateWidget(old);
    if (old.zoom == widget.zoom) return;
    _hide?.cancel();
    _shown = true;
    _hide = Timer(
      const Duration(milliseconds: 1500),
      () => setState(() => _shown = false),
    );
  }

  @override
  void dispose() {
    _hide?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final still = MediaQuery.disableAnimationsOf(context);
    return IgnorePointer(
      child: AnimatedSwitcher(
        duration: still ? Duration.zero : WsMetrics.motionPanel,
        child: _shown
            ? DecoratedBox(
                key: const Key('zoom indicator'),
                decoration: BoxDecoration(
                  color: ws.surface,
                  borderRadius: BorderRadius.circular(WsMetrics.radiusPill),
                  border: Border.all(color: ws.border),
                  boxShadow: ws.shadow,
                ),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space3,
                    vertical: WsMetrics.space1,
                  ),
                  child: Text(
                    zoomPercent(widget.zoom),
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      fontWeight: WsMetrics.fwMedium,
                      color: ws.text,
                    ),
                  ),
                ),
              )
            : const SizedBox.shrink(),
      ),
    );
  }
}

class ZoomRow extends StatelessWidget {
  const ZoomRow({super.key, required this.page, required this.enabled});

  final BrowserPage page;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    const reason = 'Open a page first.';
    return Container(
      height: WsMetrics.rowMenu,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          Expanded(
            child: Text(
              'Zoom',
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.minus,
            tooltip: 'Zoom out',
            disabledReason: reason,
            onPressed: enabled ? page.zoomOut : null,
          ),
          SizedBox(
            width: 48,
            child: Text(
              zoomPercent(page.zoom),
              key: const Key('zoom percent'),
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.plus,
            tooltip: 'Zoom in',
            disabledReason: reason,
            onPressed: enabled ? page.zoomIn : null,
          ),
          LiquidIconButton(
            icon: LucideIcons.rotateCcw,
            tooltip: 'Reset zoom',
            disabledReason: reason,
            onPressed: enabled ? page.resetZoom : null,
          ),
        ],
      ),
    );
  }
}
