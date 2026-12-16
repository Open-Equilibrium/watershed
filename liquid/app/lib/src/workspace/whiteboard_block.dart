import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/drawing.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board.dart';
import '../whiteboard/board_controller.dart';
import '../whiteboard/board_surface.dart';
import '../whiteboard/board_tools.dart';
import '../whiteboard/document_pages.dart';
import '../whiteboard/ink_geometry.dart';
import 'block_bar.dart';
import 'focus_gate.dart';
import 'media_block.dart';
import 'page_views.dart';
import 'workspace_state.dart';

const whiteboardHeight = 360.0;

const documentHeight = 560.0;

Size _sizeOf(GlobalKey key) => switch (key.currentContext?.findRenderObject()) {
  final RenderBox box when box.hasSize => box.size,
  _ => Size.zero,
};

class BlankLineInk extends StatefulWidget {
  const BlankLineInk({super.key, required this.views, required this.child});

  final PageViews views;
  final Widget child;

  @override
  State<BlankLineInk> createState() => _BlankLineInkState();
}

class _BlankLineInkState extends State<BlankLineInk> {
  final _ink = <InkPoint>[];
  int? _pointer;

  InkPoint _at(PointerEvent event) => InkPoint(
    event.localPosition.dx + boardOrigin.dx,
    event.localPosition.dy + boardOrigin.dy,
    event.pressure.clamp(0.05, 1.0),
  );

  void _down(PointerDownEvent event) {
    if (event.kind != PointerDeviceKind.stylus || _pointer != null) return;
    _pointer = event.pointer;
    _ink
      ..clear()
      ..add(_at(event));
  }

  void _move(PointerMoveEvent event) {
    if (event.pointer == _pointer) _ink.add(_at(event));
  }

  void _up(PointerEvent event) {
    if (event.pointer != _pointer) return;
    _pointer = null;
    final ink = [..._ink];
    _ink.clear();
    if (ink.length > 1) widget.views.state.track(_draw(ink));
  }

  Future<void> _draw(List<InkPoint> ink) async {
    final views = widget.views;
    if ((views.count ?? 0) != 0) return;
    final request = views.beginRequest();
    try {
      final added = await views.write(
        mutation(BridgeMutationKind.addWhiteboardBlock, page: views.page),
        const [],
      );
      views.focusBoard.value = (view: added.view, request: request);
      final block = added.block;
      if (block == null) return;
      await views.write(
        mutation(
          BridgeMutationKind.editDrawing,
          page: views.page,
          block: block,
          drawing: BridgeDrawingEdit(
            add: inkStrokes(
              ink,
              color: boardTools.colorOf(BoardTool.pen),
              width: boardTools.widthOf(BoardTool.pen),
              pen: boardTools.pen,
            ),
            change: const [],
            remove: const [],
          ),
        ),
        [block],
      );
    } on Object catch (error) {
      views.state.report('Liquid did not start a Whiteboard here: $error');
    }
  }

  @override
  Widget build(BuildContext context) => Listener(
    onPointerDown: _down,
    onPointerMove: _move,
    onPointerUp: _up,
    onPointerCancel: _up,
    child: widget.child,
  );
}

class WhiteboardBlock extends StatelessWidget {
  const WhiteboardBlock({super.key, required this.views, required this.view});

  final PageViews views;
  final BridgeView view;

  @override
  Widget build(BuildContext context) => DrawingFrame(
    views: views,
    view: view,
    name: 'whiteboard',
    height: whiteboardHeight,
  );
}

class DrawingFrame extends StatefulWidget {
  const DrawingFrame({
    super.key,
    required this.views,
    required this.view,
    required this.name,
    required this.height,
    this.buttons = const [],
    this.framed = true,
    this.bar = true,
  });

  final PageViews views;
  final BridgeView view;

  final String name;
  final double height;

  final List<Widget> buttons;

  final bool framed;

  final bool bar;

  @override
  State<DrawingFrame> createState() => _DrawingFrameState();
}

class _DrawingFrameState extends State<DrawingFrame> implements CellDrop {
  late final BoardController _board = widget.views.boardFor(widget.view);
  final _focus = FocusNode(debugLabel: 'Drawing');
  final _surface = GlobalKey<BoardSurfaceState>();
  final _more = OverlayPortalController();
  final _frame = GlobalKey(debugLabel: 'Drawing frame');
  final _below = OverlayPortalController();
  var _hovered = false;

  Size _size() => _sizeOf(_frame);

  @override
  void initState() {
    super.initState();
    unawaited(_board.read());
    if (_board.pictures) widget.views.cellDrops[widget.view.id] = this;
    _focus.addListener(_changed);
    _board.addListener(_followPages);
    widget.views.focusBoard.addListener(_takeFocus);
    WidgetsBinding.instance.addPostFrameCallback((_) => _takeFocus());
  }

  void _changed() {
    if (!mounted) return;
    if (!widget.framed) {
      _focus.hasFocus ? _below.show() : _below.hide();
    }
    setState(() {});
  }

  void _takeFocus() {
    final board = widget.views.focusBoard.value;
    if (!mounted || board == null || board.view != widget.view.id) return;
    widget.views.focusBoard.value = null;
    focusAfterWait(
      board.request,
      _focus,
      then: () {
        boardTools.tool = BoardTool.pen;
      },
    );
  }

  void _followPages() {
    if (!mounted || !_board.paged) return;
    followPages(_board, _size());
  }

  RenderBox? get _canvasBox {
    final box = _surface.currentContext?.findRenderObject();
    return box is RenderBox && box.hasSize ? box : null;
  }

  @override
  bool hover(Offset global) {
    final box = _canvasBox;
    return box != null &&
        (box.localToGlobal(Offset.zero) & box.size).contains(global);
  }

  @override
  void leave() {}

  @override
  Future<void> drop(List<MediaSource> sources, Offset global) {
    final box = _canvasBox!;
    return _board.placeFiles(
      sources,
      _board.toBoard(box.globalToLocal(global)),
    );
  }

  @override
  void dispose() {
    if (widget.views.cellDrops[widget.view.id] == this) {
      widget.views.cellDrops.remove(widget.view.id);
    }
    _board.removeListener(_followPages);
    widget.views.focusBoard.removeListener(_takeFocus);
    widget.views.releaseBoard(widget.view);
    _focus.dispose();
    super.dispose();
  }

  void _delete() {
    _more.hide();
    unawaited(
      widget.views
          .write(
            mutation(
              BridgeMutationKind.removeView,
              page: widget.views.page,
              view: widget.view.id,
            ),
            [widget.view.block],
          )
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final focused = _focus.hasFocus;
    final name = widget.name;
    final frame = TapRegion(
      groupId: _focus,
      onTapOutside: (_) {
        if (_focus.hasFocus) _focus.unfocus();
      },
      child: Focus(
        focusNode: _focus,
        onKeyEvent: (_, event) =>
            _surface.currentState?.key(event) ?? KeyEventResult.ignored,
        child: MouseRegion(
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: Container(
            key: _frame,
            height: widget.height,
            margin: widget.framed
                ? const EdgeInsets.symmetric(vertical: WsMetrics.space1)
                : null,
            decoration: widget.framed
                ? BoxDecoration(
                    color: _board.paged ? ws.subtle : ws.canvas,
                    borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
                    border: Border.all(
                      color: focused ? ws.accent : ws.border,
                      width: focused ? 1.5 : 1,
                    ),
                  )
                : BoxDecoration(
                    border: focused
                        ? Border.all(color: ws.accent, width: 1.5)
                        : null,
                  ),
            clipBehavior: widget.framed ? Clip.antiAlias : Clip.none,
            child: Stack(
              key: Key(name),
              clipBehavior: Clip.none,
              children: [
                Positioned.fill(
                  child: BoardSurface(
                    key: _surface,
                    board: _board,
                    focused: focused,
                    onFocus: _focus.requestFocus,
                    onLeave: _focus.unfocus,
                  ),
                ),
                if (_board.paged && _board.sheets.length > 1)
                  Positioned(
                    left: 12,
                    bottom: 12,
                    child: PageCounter(board: _board, size: _size),
                  ),
                if (focused && widget.framed) ...[
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 12,
                    child: Center(child: BoardToolBars(board: _board)),
                  ),
                  Positioned(
                    right: 10,
                    bottom: 12,
                    child: ZoomBar(board: _board, size: _size),
                  ),
                ],
                if (widget.bar)
                  Positioned(
                    key: ValueKey('$name bar'),
                    top: WsMetrics.space2,
                    right: WsMetrics.space2,
                    child: BlockBar(
                      name: name,
                      more: _more,
                      hovered: _hovered,
                      buttons: [
                        LiquidIconButton(
                          key: Key('$name full screen'),
                          icon: LucideIcons.maximize2,
                          tooltip: 'Full screen',
                          onPressed: () => widget.views.fullBoard.value = (
                            view: widget.view,
                            request: widget.views.beginRequest(),
                          ),
                        ),
                        ...widget.buttons,
                      ],
                      rows: [
                        MenuRow(
                          key: ValueKey('$name Delete'),
                          icon: LucideIcons.trash,
                          label: 'Delete',
                          danger: true,
                          onTap: _delete,
                        ),
                      ],
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    if (widget.framed) return frame;
    return OverlayPortal.overlayChildLayoutBuilder(
      controller: _below,
      overlayChildBuilder: (context, info) {
        final anchor = MatrixUtils.transformRect(
          info.childPaintTransform,
          Offset.zero & info.childSize,
        );
        return Positioned(
          left: anchor.left,
          top: anchor.bottom + 8,
          child: TapRegion(
            groupId: _focus,
            child: BoardToolBars(board: _board),
          ),
        );
      },
      child: frame,
    );
  }
}

void followPages(BoardController board, Size size) {
  final view = Rect.fromLTWH(
    board.origin.dx,
    board.origin.dy,
    size.width / board.zoom,
    size.height / board.zoom,
  );
  final shown = [
    for (final (index, sheet) in board.sheets.indexed)
      if (sheet.overlaps(view)) index,
  ];
  if (shown.isEmpty) return;
  board.showPages(shown.first, shown.last + 3 - shown.first);
}

class PageCounter extends StatelessWidget {
  const PageCounter({super.key, required this.board, required this.size});

  final BoardController board;

  final Size Function() size;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: board,
      builder: (context, _) {
        final middle = board.toBoard(size().center(Offset.zero));
        final page = board.pages?.pageNear(middle) ?? 0;
        return Container(
          key: const Key('page counter'),
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
          decoration: BoxDecoration(
            color: ws.surface,
            borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
            boxShadow: ws.shadow,
          ),
          child: Text(
            '${page + 1} / ${board.sheets.length}',
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted),
          ),
        );
      },
    );
  }
}

class DrawingFullScreen extends StatefulWidget {
  const DrawingFullScreen({
    super.key,
    required this.views,
    required this.view,
    required this.request,
  });

  final PageViews views;
  final BridgeView view;
  final Object request;

  @override
  State<DrawingFullScreen> createState() => _DrawingFullScreenState();
}

class _DrawingFullScreenState extends State<DrawingFullScreen> {
  late final BoardController _board = widget.views.boardFor(widget.view);
  final _focus = FocusNode(debugLabel: 'Drawing full screen');
  final _surface = GlobalKey<BoardSurfaceState>();
  final _canvas = GlobalKey();

  @override
  void initState() {
    super.initState();
    _board.addListener(_followPages);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(widget.request, _focus);
    });
  }

  void _followPages() {
    if (_board.paged) followPages(_board, _size());
  }

  @override
  void dispose() {
    _board.removeListener(_followPages);
    widget.views.releaseBoard(widget.view);
    _focus.dispose();
    super.dispose();
  }

  void _done() => widget.views.fullBoard.value = null;

  Size _size() => _sizeOf(_canvas);

  int _page() =>
      _board.pages?.pageNear(
        _board.origin + const Offset(0, DocumentPages.gap),
      ) ??
      0;

  void _show(int index) {
    final sheets = _board.sheets;
    if (sheets.isEmpty) return;
    final sheet = sheets[index.clamp(0, sheets.length - 1)];
    final size = _size();
    _board
      ..zoom = (size.width / (sheet.width + 2 * DocumentPages.gap)).clamp(
        BoardController.minZoom,
        BoardController.maxZoom,
      )
      ..origin = Offset(
        sheet.center.dx - size.width / 2 / _board.zoom,
        sheet.top - DocumentPages.gap,
      )
      ..notifyListeners();
  }

  KeyEventResult _key(KeyEvent event) {
    if (_board.paged && event is! KeyUpEvent && !editingText()) {
      switch (event.logicalKey) {
        case LogicalKeyboardKey.arrowDown:
          _show(_page() + 1);
          return KeyEventResult.handled;
        case LogicalKeyboardKey.arrowUp:
          _show(_page() - 1);
          return KeyEventResult.handled;
      }
    }
    return _surface.currentState?.key(event) ?? KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final paged = _board.paged;
    return Focus(
      focusNode: _focus,
      onKeyEvent: (_, event) => _key(event),
      child: ColoredBox(
        key: const Key('whiteboard full'),
        color: paged ? ws.subtle : ws.canvas,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              height: WsMetrics.rowHeader,
              padding: const EdgeInsets.only(
                left: WsMetrics.space6,
                right: WsMetrics.space4,
              ),
              decoration: BoxDecoration(
                color: ws.canvas,
                border: Border(bottom: BorderSide(color: ws.border)),
              ),
              child: Row(
                children: [
                  Icon(
                    paged ? LucideIcons.file : LucideIcons.presentation,
                    size: WsMetrics.iconSm,
                    color: ws.textMuted,
                  ),
                  const SizedBox(width: WsMetrics.space2),
                  Flexible(
                    child: Text(
                      _board.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        color: ws.text,
                        fontWeight: WsMetrics.fwMedium,
                      ),
                    ),
                  ),
                  const Spacer(),
                  if (paged && _board.sheets.length > 1) ...[
                    PageCounter(board: _board, size: _size),
                    const SizedBox(width: WsMetrics.space2),
                  ],
                  GhostButton(
                    key: const Key('whiteboard fit'),
                    label: paged ? 'Fit width' : 'Fit',
                    onPressed: () =>
                        paged ? _show(_page()) : _board.fit(_size()),
                  ),
                  const SizedBox(width: WsMetrics.space1),
                  SecondaryButton(
                    key: const Key('whiteboard done'),
                    label: 'Done',
                    icon: LucideIcons.minimize2,
                    onPressed: _done,
                  ),
                ],
              ),
            ),
            Expanded(
              child: Stack(
                children: [
                  Positioned.fill(
                    key: _canvas,
                    child: BoardSurface(
                      key: _surface,
                      board: _board,
                      focused: true,
                      onFocus: _focus.requestFocus,
                      onLeave: _done,
                    ),
                  ),
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 12,
                    child: Center(child: BoardToolBars(board: _board)),
                  ),
                  Positioned(
                    right: 10,
                    bottom: 12,
                    child: ZoomBar(board: _board, size: _size),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
