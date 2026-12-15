import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/events.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _minHeight = 80;
const _maxHeight = 2000;
const _maxFitHeight = 20000;
const _columnWidth = 728.0;
const _cacheSize = 200;
final _measured = <String, double>{};

int _clamp(num height) => height.round().clamp(_minHeight, _maxHeight);

int _measuredAt(List<BridgeRenderHeight> heights, double width) {
  final above = heights.indexWhere((entry) => entry.width >= width);
  if (above == -1) return heights.last.height;
  final low = heights[above].width == width ? above : math.max(0, above - 1);
  return math.max(heights[low].height, heights[above].height);
}

int htmlRenderFrameHeight(
  BridgeHtmlRender render,
  double width,
  double? contentHeight,
) {
  if (contentHeight != null) {
    return contentHeight.ceil().clamp(_minHeight, _maxFitHeight);
  }
  final heights = render.heights;
  if (heights.isEmpty) return _clamp(render.height);
  final cap = _measuredAt(heights, _columnWidth) > render.height
      ? render.height
      : _maxHeight;
  return _clamp(math.min(cap, _measuredAt(heights, width)));
}

@immutable
class HtmlRenderPage {
  const HtmlRenderPage({
    required this.html,
    required this.theme,
    required this.zoom,
    required this.onHeight,
  });

  final String html;
  final Map<String, Object> theme;
  final double zoom;
  final ValueChanged<double> onHeight;
}

typedef HtmlRenderView = Widget Function(HtmlRenderPage page);

String cssHex(Color color) =>
    '#${[color.r, color.g, color.b].map((c) => (c * 255).round().toRadixString(16).padLeft(2, '0')).join()}';

String htmlWithBackground(String html, String background) {
  final style = '<style>html,body{background:$background}</style>';
  final head = RegExp('<head[^>]*>', caseSensitive: false).firstMatch(html);
  if (head != null) return html.replaceRange(head.end, head.end, style);
  final doctype = RegExp(
    r'^\s*<!doctype[^>]*>',
    caseSensitive: false,
  ).firstMatch(html);
  final at = doctype?.end ?? 0;
  return html.replaceRange(at, at, style);
}

Map<String, Object> htmlRenderTheme(BuildContext context) {
  final ws = context.ws;
  final dark = Theme.of(context).brightness == Brightness.dark;
  final chart = dark
      ? ['#2dd4bf', '#fbbf24', '#c084fc', '#fb7185', '#a3e635']
      : ['#0d9488', '#d97706', '#9333ea', '#e11d48', '#65a30d'];
  return {
    'appearance': dark ? 'dark' : 'light',
    'variables': {
      '--background': cssHex(ws.canvas),
      '--foreground': cssHex(ws.text),
      '--muted': cssHex(ws.subtle),
      '--muted-foreground': cssHex(ws.textMuted),
      '--card': cssHex(ws.surface),
      '--card-foreground': cssHex(ws.text),
      '--popover': cssHex(ws.surface),
      '--popover-foreground': cssHex(ws.text),
      '--secondary': cssHex(ws.hover),
      '--secondary-foreground': cssHex(ws.text),
      '--border': cssHex(ws.border),
      '--input': cssHex(ws.borderStrong),
      '--ring': cssHex(ws.focus),
      '--primary': cssHex(ws.accent),
      '--primary-foreground': cssHex(ws.onAccent),
      '--accent': cssHex(ws.accent),
      '--accent-foreground': cssHex(ws.onAccent),
      '--accent-surface': cssHex(ws.accentSubtle),
      '--accent-surface-foreground': cssHex(ws.text),
      '--destructive': cssHex(ws.danger),
      '--destructive-foreground': cssHex(ws.danger),
      '--destructive-surface': cssHex(ws.dangerSubtle),
      '--warning': cssHex(ws.warning),
      '--warning-foreground': cssHex(ws.warning),
      '--warning-surface': cssHex(ws.warningSubtle),
      '--success': '#10b981',
      '--success-foreground': dark ? '#34d399' : '#047857',
      '--info': '#3b82f6',
      '--info-foreground': dark ? '#60a5fa' : '#1d4ed8',
      '--code-background': cssHex(ws.subtle),
      '--code-foreground': cssHex(ws.text),
      '--chart-1': cssHex(ws.accent),
      for (final (index, color) in chart.indexed) '--chart-${index + 2}': color,
      '--radius': '0.625rem',
      '--font-sans': '-apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif',
      '--font-mono': WsMetrics.fontMono.map((font) => '"$font"').join(', '),
    },
  };
}

class HtmlRenderRow extends StatefulWidget {
  const HtmlRenderRow({
    super.key,
    required this.render,
    required this.load,
    required this.view,
  });

  final BridgeHtmlRender render;
  final Future<String> Function() load;
  final HtmlRenderView view;

  @override
  State<HtmlRenderRow> createState() => _HtmlRenderRowState();
}

class _HtmlRenderRowState extends State<HtmlRenderRow> {
  late final Future<String> _page = widget.load();
  late double? _content = _measured[widget.render.attachmentId];

  void _height(double height) {
    if (!height.isFinite || height <= 0 || height == _content) return;
    _measured.remove(widget.render.attachmentId);
    _measured[widget.render.attachmentId] = height;
    while (_measured.length > _cacheSize) {
      _measured.remove(_measured.keys.first);
    }
    if (mounted) setState(() => _content = height);
  }

  Future<void> _expand(String html) => showDialog<void>(
    context: context,
    builder: (context) =>
        _HtmlRenderDialog(render: widget.render, html: html, view: widget.view),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LayoutBuilder(
      builder: (context, box) => FutureBuilder<String>(
        future: _page,
        builder: (context, snapshot) {
          final height = htmlRenderFrameHeight(
            widget.render,
            box.maxWidth,
            _content,
          ).toDouble();
          if (snapshot.hasError) {
            return Text(
              'Unable to load ${widget.render.title}',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            );
          }
          final html = snapshot.data;
          return SizedBox(
            key: const Key('html render frame'),
            height: height,
            child: html == null
                ? const SizedBox.expand()
                : Stack(
                    children: [
                      Positioned.fill(
                        child: ClipRRect(
                          borderRadius: BorderRadius.circular(
                            WsMetrics.radiusLg,
                          ),
                          child: widget.view(
                            HtmlRenderPage(
                              html: html,
                              theme: htmlRenderTheme(context),
                              zoom: 1,
                              onHeight: _height,
                            ),
                          ),
                        ),
                      ),
                      Positioned(
                        top: WsMetrics.space2,
                        right: WsMetrics.space2,
                        child: LiquidIconButton(
                          icon: LucideIcons.maximize2,
                          tooltip: 'Open full screen',
                          onPressed: () => unawaited(_expand(html)),
                        ),
                      ),
                    ],
                  ),
          );
        },
      ),
    );
  }
}

class _HtmlRenderDialog extends StatefulWidget {
  const _HtmlRenderDialog({
    required this.render,
    required this.html,
    required this.view,
  });

  final BridgeHtmlRender render;
  final String html;
  final HtmlRenderView view;

  @override
  State<_HtmlRenderDialog> createState() => _HtmlRenderDialogState();
}

class _HtmlRenderDialogState extends State<_HtmlRenderDialog> {
  var _zoom = 1.0;
  double? _content;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final size = MediaQuery.sizeOf(context);
    final width = math.min(size.width * 0.92, 1176.0);
    final height = math.min(
      htmlRenderFrameHeight(widget.render, width / _zoom, _content) * _zoom,
      size.height * 0.8,
    );
    return Dialog(
      backgroundColor: ws.surface,
      child: Semantics(
        label: 'Expanded ${widget.render.title} preview',
        child: SizedBox(
          width: width,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Align(
                alignment: Alignment.centerRight,
                child: LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: () => Navigator.of(context).pop(),
                ),
              ),
              Flexible(
                child: SizedBox(
                  height: height,
                  child: widget.view(
                    HtmlRenderPage(
                      html: widget.html,
                      theme: htmlRenderTheme(context),
                      zoom: _zoom,
                      onHeight: (height) {
                        if (mounted) setState(() => _content = height);
                      },
                    ),
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(WsMetrics.space3),
                child: Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Expanded(
                      child: Text(
                        widget.render.title,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontWeight: WsMetrics.fwMedium,
                          color: ws.text,
                        ),
                      ),
                    ),
                    LiquidIconButton(
                      icon: LucideIcons.minus,
                      tooltip: 'Zoom out',
                      disabledReason: 'Already at 50%.',
                      onPressed: _zoom <= 0.5
                          ? null
                          : () => setState(() => _zoom -= 0.25),
                    ),
                    Tooltip(
                      message: 'Reset zoom',
                      child: TextButton(
                        onPressed: () => setState(() => _zoom = 1),
                        child: Text('${(_zoom * 100).round()}%'),
                      ),
                    ),
                    LiquidIconButton(
                      icon: LucideIcons.plus,
                      tooltip: 'Zoom in',
                      disabledReason: 'Already at 200%.',
                      onPressed: _zoom >= 2
                          ? null
                          : () => setState(() => _zoom += 0.25),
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
