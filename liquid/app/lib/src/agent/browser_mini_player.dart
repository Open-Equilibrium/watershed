import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../browser/browser_engine.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_tab.dart';
import 'browser_unreachable.dart';

const _gap = 12.0;
const _radius = 12.0;
const _start = Size(320, 320);
const _min = Size(240, 150);
const _edge = 8.0;

enum _Side {
  north,
  south,
  west,
  east,
  northwest,
  northeast,
  southwest,
  southeast;

  bool get top => this == north || this == northwest || this == northeast;
  bool get bottom => this == south || this == southwest || this == southeast;
  bool get left => this == west || this == northwest || this == southwest;
  bool get right => this == east || this == northeast || this == southeast;
}

class BrowserMiniPlayer extends StatefulWidget {
  const BrowserMiniPlayer({
    super.key,
    this.page,
    this.view,
    required this.onDock,
    required this.onClose,
    required this.onError,
  }) : assert(page != null || view != null);

  final BrowserPage? page;
  final Widget? view;
  final VoidCallback onDock;
  final VoidCallback onClose;
  final ValueChanged<String> onError;

  @override
  State<BrowserMiniPlayer> createState() => _BrowserMiniPlayerState();
}

class _BrowserMiniPlayerState extends State<BrowserMiniPlayer> {
  Rect? _frame;
  StreamSubscription<String>? _failures;

  @override
  void initState() {
    super.initState();
    _failures = widget.page?.failures.listen(widget.onError);
  }

  @override
  void didUpdateWidget(BrowserMiniPlayer old) {
    super.didUpdateWidget(old);
    if (!identical(old.page, widget.page)) {
      unawaited(_failures?.cancel());
      _failures = widget.page?.failures.listen(widget.onError);
    }
  }

  @override
  void dispose() {
    unawaited(_failures?.cancel());
    super.dispose();
  }

  Rect _fit(Rect frame, Size area) {
    final width = frame.width.clamp(
      math.min(_min.width, area.width),
      math.max(_min.width, area.width - 2 * _gap),
    );
    final height = frame.height.clamp(
      math.min(_min.height, area.height),
      math.max(_min.height, area.height - 2 * _gap),
    );
    final left = frame.left.clamp(
      _gap,
      math.max(_gap, area.width - _gap - width),
    );
    final top = frame.top.clamp(
      _gap,
      math.max(_gap, area.height - _gap - height),
    );
    return Rect.fromLTWH(
      left.toDouble(),
      top.toDouble(),
      width.toDouble(),
      height.toDouble(),
    );
  }

  void _move(Offset delta, Size area) =>
      setState(() => _frame = _fit(_frame!.shift(delta), area));

  void _resize(_Side side, Offset delta, Size area) {
    var frame = _frame!;
    var left = frame.left;
    var top = frame.top;
    var right = frame.right;
    var bottom = frame.bottom;
    if (side.left) left = math.min(left + delta.dx, right - _min.width);
    if (side.right) right = math.max(right + delta.dx, left + _min.width);
    if (side.top) top = math.min(top + delta.dy, bottom - _min.height);
    if (side.bottom) bottom = math.max(bottom + delta.dy, top + _min.height);
    frame = Rect.fromLTRB(left, top, right, bottom);
    setState(() => _frame = _fit(frame, area));
  }

  @override
  Widget build(BuildContext context) => Positioned.fill(
    child: LayoutBuilder(
      builder: (context, box) {
        final area = box.biggest;
        final frame = _fit(
          _frame ??
              Rect.fromLTWH(
                area.width - _gap - _start.width,
                area.height - _gap - _start.height,
                _start.width,
                _start.height,
              ),
          area,
        );
        _frame = frame;
        return Stack(
          children: [
            Positioned.fromRect(rect: frame, child: _player(context, area)),
          ],
        );
      },
    ),
  );

  Widget _player(BuildContext context, Size area) {
    final ws = context.ws;
    return Semantics(
      label: 'Floating browser preview',
      child: Stack(
        key: const Key('browser mini player'),
        clipBehavior: Clip.none,
        children: [
          Positioned.fill(
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(_radius),
                border: Border.all(color: ws.border),
                boxShadow: ws.shadow,
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(_radius),
                child: widget.view ?? _FloatingPage(page: widget.page!),
              ),
            ),
          ),
          Positioned(
            top: WsMetrics.space1,
            right: WsMetrics.space1,
            child: GestureDetector(
              key: const Key('browser mini player move'),
              dragStartBehavior: DragStartBehavior.down,
              onPanUpdate: (details) => _move(details.delta, area),
              child: MouseRegion(
                cursor: SystemMouseCursors.grab,
                child: Container(
                  padding: const EdgeInsets.all(2),
                  decoration: roundedBox(ws.surface, border: ws.border),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (widget.page case final page?)
                        ListenableBuilder(
                          listenable: page,
                          builder: (context, _) => LiquidIconButton(
                            icon: LucideIcons.pictureInPicture2,
                            on: page.separate,
                            tooltip: page.separate
                                ? 'Close separate window'
                                : 'Pop into separate window',
                            semanticsLabel: page.separate
                                ? 'Close popped-out preview'
                                : 'Pop preview into separate window',
                            disabledReason: 'Open a page first.',
                            onPressed: page.status.url == null
                                ? null
                                : () => unawaited(
                                    page.separate
                                        ? page.closeSeparate()
                                        : page.openSeparate(),
                                  ),
                          ),
                        ),
                      LiquidIconButton(
                        icon: LucideIcons.panelRightOpen,
                        tooltip: 'Open preview in right panel',
                        onPressed: widget.onDock,
                      ),
                      LiquidIconButton(
                        icon: LucideIcons.x,
                        tooltip: 'Close floating preview',
                        onPressed: widget.onClose,
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
          for (final side in _Side.values) _handle(side, area),
        ],
      ),
    );
  }

  Widget _handle(_Side side, Size area) {
    final corner = (side.top || side.bottom) && (side.left || side.right);
    final cursor = switch (side) {
      _Side.north || _Side.south => SystemMouseCursors.resizeUpDown,
      _Side.west || _Side.east => SystemMouseCursors.resizeLeftRight,
      _Side.northwest ||
      _Side.southeast => SystemMouseCursors.resizeUpLeftDownRight,
      _ => SystemMouseCursors.resizeUpRightDownLeft,
    };
    return Positioned(
      left: side.right ? null : 0,
      right: side.left ? null : 0,
      top: side.bottom ? null : 0,
      bottom: side.top ? null : 0,
      width: corner ? 2 * _edge : (side.left || side.right ? _edge : null),
      height: corner ? 2 * _edge : (side.top || side.bottom ? _edge : null),
      child: GestureDetector(
        key: Key('browser mini player resize ${side.name}'),
        dragStartBehavior: DragStartBehavior.down,
        onPanUpdate: (details) => _resize(side, details.delta, area),
        child: MouseRegion(cursor: cursor, child: const SizedBox.expand()),
      ),
    );
  }
}

class _FloatingPage extends StatelessWidget {
  const _FloatingPage({required this.page});

  final BrowserPage page;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: page,
    builder: (context, _) {
      final BrowserStatus(:url, :failure, :loading) = page.status;
      return Stack(
        children: [
          Positioned.fill(child: BrowserPageView(page: page)),
          if (url != null && failure != null && !loading)
            Positioned.fill(
              child: BrowserUnreachable(
                url: url,
                failure: failure,
                onReload: () => unawaited(page.load(url)),
              ),
            ),
          if (page.offers.isNotEmpty)
            Positioned(
              left: WsMetrics.space2,
              right: WsMetrics.space2,
              bottom: WsMetrics.space2,
              child: BrowserOffers(page: page),
            ),
        ],
      );
    },
  );
}
