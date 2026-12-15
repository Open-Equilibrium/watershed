import 'dart:async';
import 'dart:math' as math;

import 'focus_gate.dart';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'arrange_layout.dart';
import 'page_views.dart';
import 'table_rows.dart';
import 'workspace_state.dart';

typedef BlockBuilder = Widget Function(
  BridgeView view,
  int index, {
  required bool wide,
  required bool flow,
});

class ArrangedPage extends StatefulWidget {
  const ArrangedPage({super.key, required this.views, required this.block});

  final PageViews views;
  final BlockBuilder block;

  @override
  State<ArrangedPage> createState() => _ArrangedPageState();
}

typedef _Drag = ({String lead, _Edge edge, Offset by});

enum _Edge { move, width, height }

const _reorderBy = 24.0;
const _rowsRange = (3, 50);

class _ArrangedPageState extends State<ArrangedPage> {
  List<BridgeView> _all = const [];
  final _heights = <String, double>{};
  final _remembered = <String, double>{};
  final _asked = <String>{};
  String? _selected;
  _Drag? _drag;
  bool _narrow = false;
  Offset? _dragFrom;
  int _reads = 0;
  final _keys = FocusNode(debugLabel: 'Arrange mode');
  Timer? _keep;

  PageViews get _views => widget.views;

  @override
  void initState() {
    super.initState();
    _views.addListener(_reread);
    _views.arranging.addListener(_arranging);
    _views.narrowPreview.addListener(_changed);
    _selected = _views.takeArrangeFrom();
    if (_views.arranging.value) {
      final request = _views.arrangeRequest;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) focusAfterWait(request, _keys);
      });
    }
    unawaited(_read());
  }

  @override
  void dispose() {
    _views.removeListener(_reread);
    _views.arranging.removeListener(_arranging);
    _views.narrowPreview.removeListener(_changed);
    _keep?.cancel();
    _keepHeights();
    _keys.dispose();
    _views.tileTops.clear();
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  void _arranging() {
    if (!mounted) return;
    setState(() => _selected = _views.takeArrangeFrom());
    if (_views.arranging.value) focusAfterWait(_views.arrangeRequest, _keys);
  }

  void _reread() => unawaited(_read());

  Future<void> _read() async {
    final read = ++_reads;
    final views = <BridgeView>[];
    try {
      var count = 1;
      for (var start = 0; start < count; start += window) {
        final answer = await _views.state.read(
          query(BridgeQueryKind.views, page: _views.page, start: start),
        );
        count = answer.count;
        views.addAll(answer.views);
      }
    } on Object {
      return;
    }
    if (!mounted || read != _reads) return;
    setState(() => _all = views);
    for (final tile in tilesOf(views)) {
      final lead = tile.lead.id;
      if (read != _reads) return;
      if (_heights.containsKey('|$lead') || !_asked.add(lead)) continue;
      try {
        final kept = await _views.state.workspace.remembered(
          key: 'height/$lead',
        );
        final height = double.tryParse(kept ?? '');
        if (height != null && mounted && !_heights.containsKey('|$lead')) {
          setState(() => _heights['|$lead'] = _remembered[lead] = height);
        }
      } on Object {
        return;
      }
    }
  }

  String get _mode =>
      '${_views.arranging.value ? 'arranging' : ''}${_narrow ? ' narrow' : ''}|';

  double? _heightOf(String key) => _heights['$_mode$key'] ?? _heights['|$key'];

  void _measured(String measuredKey, double height) {
    final key = '$_mode$measuredKey';
    if ((_heights[key] ?? -1) - height case final diff when diff.abs() < 1) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      setState(() => _heights[key] = height);
      _keep?.cancel();
      _keep = Timer(const Duration(seconds: 1), _keepHeights);
    });
  }

  void _keepHeights() {
    for (final MapEntry(key: measured, :value) in _heights.entries) {
      if (!measured.startsWith('|')) continue;
      final key = measured.substring(1);
      if (_remembered[key] == value) continue;
      _remembered[key] = value;
      unawaited(
        _views.state.workspace
            .remember(key: 'height/$key', value: value.round().toString())
            .then((_) {}, onError: (Object _) {}),
      );
    }
  }

  double _estimate(TileSpec tile) => tile.section ? 120 : 320;

  void _write(BridgeMutation change) => unawaited(
    _views.write(change, const []).then((_) {}, onError: (Object _) {}),
  );

  BridgeTile? _tileOf(int column, int span, int? rows) =>
      column == 0 && span == gridColumns && rows == null
      ? null
      : BridgeTile(column: column, span: span, rows: rows);

  void _setTile(TileSpec tile, int column, int span) {
    span = span.clamp(1, gridColumns);
    column = column.clamp(0, gridColumns - span);
    if (column == tile.column && span == tile.span) return;
    _write(
      mutation(
        BridgeMutationKind.setTile,
        page: _views.page,
        view: tile.lead.id,
        tile: _tileOf(column, span, tile.rows),
      ),
    );
  }

  void _setRows(TileSpec tile, double by) {
    final rows = ((tile.rows ?? tableShownRows) + by / WsMetrics.rowTable)
        .round()
        .clamp(_rowsRange.$1, _rowsRange.$2);
    if (rows == (tile.rows ?? tableShownRows)) return;
    _write(
      mutation(
        BridgeMutationKind.setTile,
        page: _views.page,
        view: tile.lead.id,
        tile: _tileOf(tile.column, tile.span, rows),
      ),
    );
  }

  void _move(List<TileSpec> tiles, int from, int? afterTile) {
    final tile = tiles[from];
    final after = afterTile == null ? null : tiles[afterTile];
    if (afterTile == from ||
        afterTile == from - 1 ||
        (afterTile == null && from == 0)) {
      return;
    }
    final rest = [
      for (final (index, shown) in tiles.indexed)
        if (index != from) shown,
    ];
    final at = after == null ? 0 : rest.indexOf(after) + 1;
    final before = at == 0 ? null : rest[at - 1];
    _write(
      mutation(
        BridgeMutationKind.moveViews,
        page: _views.page,
        view: tile.lead.id,
        lastView: tile.lead.id,
        after: before?.lead.id,
      ),
    );
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!_views.arranging.value || event is KeyUpEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.escape) {
      _views.arranging.value = false;
      return KeyEventResult.handled;
    }
    final tiles = tilesOf(_all);
    final at = tiles.indexWhere((tile) => tile.lead.id == _selected);
    if (at < 0) return KeyEventResult.ignored;
    final tile = tiles[at];
    final resize = HardwareKeyboard.instance.isAltPressed;
    switch (key) {
      case LogicalKeyboardKey.arrowLeft || LogicalKeyboardKey.arrowRight
          when !_narrow:
        final by = key == LogicalKeyboardKey.arrowLeft ? -1 : 1;
        if (resize) {
          _setTile(tile, tile.column, tile.span + by);
        } else {
          _setTile(tile, tile.column + by, tile.span);
        }
      case LogicalKeyboardKey.arrowUp when at > 0:
        _move(tiles, at, at - 2 < 0 ? null : at - 2);
      case LogicalKeyboardKey.arrowDown when at + 1 < tiles.length:
        _move(tiles, at, at + 1);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  void _dropped(
    List<TileSpec> tiles,
    List<Rect> rects,
    int index,
    _Drag drag,
    double step,
  ) {
    final tile = tiles[index];
    final rect = rects[index];
    if (drag.edge == _Edge.height) {
      _setRows(tile, drag.by.dy);
      return;
    }
    if (_narrow) {
      if (drag.edge == _Edge.move) _reorder(tiles, rects, index, drag);
      return;
    }
    if (drag.edge == _Edge.width) {
      final span = ((rect.width + drag.by.dx + tileGap) / step).round();
      _setTile(tile, tile.column, span);
      return;
    }
    final column = ((rect.left + drag.by.dx) / step).round();
    _setTile(tile, column, tile.span);
    _reorder(tiles, rects, index, drag);
  }

  void _reorder(List<TileSpec> tiles, List<Rect> rects, int index, _Drag drag) {
    if (drag.by.dy.abs() < _reorderBy) return;
    final top = rects[index].top + drag.by.dy;
    int? after;
    for (final (at, shown) in rects.indexed) {
      if (at != index && shown.top <= top) after = at;
    }
    _move(tiles, index, after);
  }

  Widget _tile({
    required TileSpec tile,
    required Rect rect,
    required double step,
    required List<TileSpec> tiles,
    required List<Rect> rects,
    required int index,
    required Widget child,
  }) {
    final ws = context.ws;
    final arranging = _views.arranging.value;
    final key = tile.lead.id;
    final measured = _Measure(
      onHeight: (height) => _measured(key, height),
      child: arranging
          ? Padding(
              padding: const EdgeInsets.all(WsMetrics.space2),
              child: child,
            )
          : child,
    );
    if (!arranging) return measured;
    final selected = _selected == tile.lead.id;
    final drag = _drag?.lead == key ? _drag : null;
    final width = drag != null && drag.edge == _Edge.width
        ? math.max(step - tileGap, rect.width + drag.by.dx)
        : rect.width;
    final span = drag != null && drag.edge == _Edge.width
        ? ((width + tileGap) / step).round()
        : tile.span;
    void dragged(_Edge edge, Offset by) =>
        setState(() => _drag = (lead: key, edge: edge, by: by));
    void end() {
      final done = _drag;
      _dragFrom = null;
      setState(() => _drag = null);
      if (done != null && done.lead == key) {
        _dropped(tiles, rects, index, done, step);
      }
    }

    Widget handle(Key handleKey, _Edge edge, Widget shown) => Listener(
      key: handleKey,
      behavior: HitTestBehavior.opaque,
      onPointerDown: (event) {
        _dragFrom = event.position;
        setState(() => _selected = tile.lead.id);
      },
      onPointerMove: (event) {
        if (_dragFrom case final from?) dragged(edge, event.position - from);
      },
      onPointerUp: (_) => end(),
      onPointerCancel: (_) {
        _dragFrom = null;
        setState(() => _drag = null);
      },
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onPanStart: (_) {},
        onPanUpdate: (_) {},
        child: MouseRegion(
          cursor: switch (edge) {
            _Edge.width => SystemMouseCursors.resizeLeftRight,
            _Edge.height => SystemMouseCursors.resizeUpDown,
            _Edge.move => SystemMouseCursors.grab,
          },
          child: shown,
        ),
      ),
    );

    final framed = Stack(
      clipBehavior: Clip.none,
      children: [
        SizedBox(
          width: width,
          child: Container(
            foregroundDecoration: BoxDecoration(
              border: Border.all(
                color: selected ? ws.accent : ws.borderStrong,
                width: selected ? 2 : 1,
              ),
              borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
            ),
            child: AbsorbPointer(child: measured),
          ),
        ),
        Positioned.fill(
          child: Listener(
            key: Key('select $key'),
            behavior: HitTestBehavior.translucent,
            onPointerDown: (_) {
              setState(() => _selected = tile.lead.id);
              _keys.requestFocus();
            },
            child: const SizedBox.expand(),
          ),
        ),
        Positioned(
          top: -6,
          left: width / 2 - 20,
          child: handle(
            Key('move $key'),
            _Edge.move,
            Container(
              width: 40,
              height: 18,
              decoration: BoxDecoration(
                color: selected ? ws.accent : ws.surface,
                border: Border.all(color: selected ? ws.accent : ws.border),
                borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
              ),
              alignment: Alignment.center,
              child: Icon(
                LucideIcons.gripVertical,
                size: WsMetrics.iconSm,
                color: selected ? ws.surface : ws.textMuted,
              ),
            ),
          ),
        ),
        Positioned(
          top: 0,
          bottom: 0,
          left: width - 6,
          child: handle(
            Key('resize $key'),
            _Edge.width,
            Center(
              child: Container(
                width: 6,
                height: 32,
                decoration: BoxDecoration(
                  color: selected ? ws.accent : ws.borderStrong,
                  borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
                ),
              ),
            ),
          ),
        ),
        if (tile.lead.kind == BridgeBlockKind.database)
          Positioned(
            bottom: 0,
            left: width / 2 - 20,
            child: handle(
              Key('height $key'),
              _Edge.height,
              Container(
                width: 40,
                height: 6,
                decoration: BoxDecoration(
                  color: selected ? ws.accent : ws.borderStrong,
                  borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
                ),
              ),
            ),
          ),
        if (selected || drag != null)
          Positioned(
            right: math.max(0, rect.width - width) + 8,
            bottom: -10,
            child: Container(
              key: const Key('tile span'),
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space2,
                vertical: 2,
              ),
              decoration: BoxDecoration(
                color: ws.accent,
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              ),
              child: Text(
                '$span of $gridColumns',
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: ws.surface,
                ),
              ),
            ),
          ),
      ],
    );
    return drag != null && drag.edge == _Edge.move
        ? Transform.translate(offset: drag.by, child: framed)
        : framed;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SliverLayoutBuilder(
      builder: (context, constraints) {
        final arranging = _views.arranging.value;
        var width = math.min(constraints.crossAxisExtent, arrangedWidth);
        final preview = arranging && _views.narrowPreview.value;
        if (preview) width = math.min(width, narrowWidth - 160);
        final narrow = preview || width < narrowWidth;
        _narrow = narrow;
        final tiles = tilesOf(_all);
        final rects = place(
          tiles,
          width: width,
          narrow: narrow,
          heightOf: (tile) => _heightOf(tile.lead.id) ?? _estimate(tile),
        );
        final step = (width + tileGap) / gridColumns;
        final total = rects.fold(
          0.0,
          (most, rect) => math.max(most, rect.bottom),
        );
        _views.tileTops
          ..clear()
          ..addAll({
            for (final (index, tile) in tiles.indexed)
              tile.lead.id:
                  constraints.precedingScrollExtent + rects[index].top,
          });
        final from = constraints.scrollOffset - 600;
        final to =
            constraints.scrollOffset + constraints.remainingPaintExtent + 600;
        return SliverToBoxAdapter(
          child: Focus(
            focusNode: _keys,
            onKeyEvent: _key,
            child: Center(
              child: SizedBox(
                key: const Key('arranged page'),
                width: width,
                height: total + (arranging ? WsMetrics.space6 : 0),
                child: Stack(
                  clipBehavior: Clip.none,
                  children: [
                    if (arranging)
                      Positioned.fill(
                        child: Row(
                          children: [
                            for (var column = 0; column < gridColumns; column++)
                              Padding(
                                padding: EdgeInsets.only(
                                  right: column + 1 < gridColumns ? tileGap : 0,
                                ),
                                child: Container(
                                  width: step - tileGap,
                                  color: ws.accentSubtle.withValues(alpha: 0.5),
                                ),
                              ),
                          ],
                        ),
                      ),
                    if (!arranging)
                      for (final (index, rect) in rects.indexed)
                        if (ruleBeside(rect, rects) case final rule?)
                          Positioned.fromRect(
                            key: ValueKey('rule ${tiles[index].lead.id}'),
                            rect: rule,
                            child: ColoredBox(color: ws.border),
                          ),
                    for (final (index, tile) in tiles.indexed)
                      if (rects[index].bottom >= from && rects[index].top <= to)
                        Positioned(
                          key: ValueKey('tile ${tile.lead.id}'),
                          left: rects[index].left,
                          top: rects[index].top,
                          width: rects[index].width,
                          child: _tile(
                            tile: tile,
                            rect: rects[index],
                            step: step,
                            tiles: tiles,
                            rects: rects,
                            index: index,
                            child: widget.block(
                              tile.lead,
                              tile.first,
                              wide: true,
                              flow: !arranging,
                            ),
                          ),
                        ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _Measure extends SingleChildRenderObjectWidget {
  const _Measure({required this.onHeight, super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderMeasure(onHeight);

  @override
  void updateRenderObject(BuildContext context, _RenderMeasure renderObject) {
    renderObject.onHeight = onHeight;
  }
}

class _RenderMeasure extends RenderProxyBox {
  _RenderMeasure(this.onHeight);

  ValueChanged<double> onHeight;

  @override
  void performLayout() {
    super.performLayout();
    onHeight(size.height);
  }
}
