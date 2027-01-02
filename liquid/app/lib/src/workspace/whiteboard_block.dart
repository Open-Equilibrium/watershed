import 'dart:async';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../drop_hint.dart';
import '../editing/line_field.dart' show textFieldFocused;
import '../owns.dart';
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
import 'media_block.dart';
import 'page_views.dart';
import 'workspace_state.dart';

const whiteboardHeight = 360.0;

const documentHeight = 560.0;

Size _sizeOf(GlobalKey key) => switch (key.currentContext?.findRenderObject()) {
  final RenderBox box when box.hasSize => box.size,
  _ => .zero,
};

class const BlankLineInk({
  super.key,
  required final PageViews views,
  required final VoidCallback onPen,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<BlankLineInk> createState() => _BlankLineInkState();
}

class _BlankLineInkState() extends State<BlankLineInk> {
  final _ink = <InkPoint>[];
  int? _pointer;
  Future<String?>? _board;
  var _drawn = Future<void>.value();

  InkPoint _at(PointerEvent event) => InkPoint(
    event.localPosition.dx + boardOrigin.dx,
    event.localPosition.dy + boardOrigin.dy,
    event.pressure.clamp(0.05, 1.0),
  );

  void _down(PointerDownEvent event) {
    if (event.kind != .stylus || _pointer != null) return;
    _pointer = event.pointer;
    widget.onPen();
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
    if (ink.length < 2) return;
    final board = _board ??= _start(widget.views);
    board.ignore();
    widget.views.state.track(_drawn = _drawn.then((_) => _draw(board, ink)));
  }

  Future<String?> _start(PageViews views) async {
    if ((views.count ?? 0) != 0) return null;
    final id = newId();
    views.focusBlock.value = id;
    final added = await views.write(
      mutation(.addWhiteboardBlock, page: views.page, id: id),
      const [],
    );
    return added.block;
  }

  Future<void> _draw(Future<String?> board, List<InkPoint> ink) async {
    final views = widget.views;
    try {
      final block = await board;
      if (block == null) {
        _board = null;
        return;
      }
      await views.write(
        mutation(
          .editDrawing,
          page: views.page,
          block: block,
          drawing: BridgeDrawingEdit(
            add: inkStrokes(
              ink,
              color: boardTools.colorOf(.pen),
              width: boardTools.widthOf(.pen),
              pen: boardTools.pen,
            ),
            change: const [],
            remove: const [],
          ),
        ),
        [block],
      );
    } on Object catch (error) {
      _board = null;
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

class const WhiteboardBlock({
  super.key,
  required final PageViews views,
  required final BridgeView view,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DrawingFrame(
    views: views,
    view: view,
    name: 'whiteboard',
    height: whiteboardHeight,
  );
}

class const DrawingFrame({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final String name,
  required final double height,
  final List<Widget> buttons = const [],
  final bool framed = true,
  final bool bar = true,
}) extends StatefulWidget {
  @override
  State<DrawingFrame> createState() => _DrawingFrameState();
}

class _DrawingFrameState()
    extends State<DrawingFrame>
    with Owns
    implements CellDrop {
  late final BoardController _board = widget.views.boardFor(widget.view);
  late final _focus = own(FocusNode(debugLabel: 'Drawing'));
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
    if (_board.takesPictures) widget.views.cellDrops[widget.view.id] = this;
    _focus.addListener(_changed);
    listen(_board, _followPages);
    listen(widget.views.focusBlock, _takeFocus);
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
    if (!mounted || widget.views.focusBlock.value != widget.view.id) return;
    widget.views.focusBlock.value = null;
    boardTools.tool = .pen;
    _focus.requestFocus();
  }

  void _followPages() {
    if (!mounted ||
        !_board.paged ||
        widget.views.fullBoard.value?.id == widget.view.id) {
      return;
    }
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
        (box.localToGlobal(.zero) & box.size).contains(global);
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
    widget.views.releaseBoard(widget.view);
    super.dispose();
  }

  void _delete() {
    _more.hide();
    unawaited(widget.views.removeBlock(widget.view));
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
        onKeyEvent: (_, event) => _surface.currentState?.key(event) ?? .ignored,
        child: MouseRegion(
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: Container(
            key: _frame,
            height: widget.height,
            margin: widget.framed
                ? const .symmetric(vertical: WsMetrics.space1)
                : null,
            decoration: widget.framed
                ? roundedBox(
                    _board.paged ? ws.subtle : ws.card,
                    border: focused ? ws.accent : ws.border,
                    width: focused ? 1.5 : 1,
                  )
                : BoxDecoration(
                    border: focused ? .all(color: ws.accent, width: 1.5) : null,
                  ),
            clipBehavior: widget.framed ? .antiAlias : .none,
            child: Stack(
              key: Key(name),
              clipBehavior: .none,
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
                if (focused && widget.framed) _boardTools(_board, _size),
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
                          onPressed: () =>
                              widget.views.fullBoard.value = widget.view,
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

Widget _boardTools(BoardController board, Size Function() size) =>
    Positioned.fill(
      bottom: 12,
      child: Align(
        alignment: .bottomCenter,
        child: SingleChildScrollView(
          reverse: true,
          hitTestBehavior: .deferToChild,
          child: LayoutBuilder(
            builder: (context, box) {
              final tools = BoardToolBars(board: board);
              final zoom = ZoomBar(board: board, size: size);
              if (box.maxWidth < 768) {
                return Wrap(
                  alignment: .center,
                  runSpacing: WsMetrics.space2,
                  children: [tools, zoom],
                );
              }
              return Stack(
                alignment: .bottomCenter,
                children: [
                  Center(child: tools),
                  Positioned(right: 10, bottom: 0, child: zoom),
                ],
              );
            },
          ),
        ),
      ),
    );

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

class const PageCounter({
  super.key,
  required final BoardController board,
  required final Size Function() size,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: board,
      builder: (context, _) {
        final middle = board.toBoard(size().center(.zero));
        final page = board.pages?.pageNear(middle) ?? 0;
        return FloatingPanel(
          key: const Key('page counter'),
          padding: const .symmetric(horizontal: 9, vertical: 3),
          child: Text(
            '${page + 1} / ${board.sheets.length}',
            style: smallStyle(ws.textMuted),
          ),
        );
      },
    );
  }
}

class const DrawingFullScreen({
  super.key,
  required final PageViews views,
  required final BridgeView view,
}) extends StatefulWidget {
  @override
  State<DrawingFullScreen> createState() => _DrawingFullScreenState();
}

class _DrawingFullScreenState() extends State<DrawingFullScreen> with Owns {
  late final BoardController _board = widget.views.boardFor(widget.view);
  late final _focus = own(FocusNode(debugLabel: 'Drawing full screen'));
  final _surface = GlobalKey<BoardSurfaceState>();
  final _canvas = GlobalKey();

  @override
  void initState() {
    super.initState();
    listen(_board, _followPages);
    listen(_board, _closeIfRemoved);
    afterBuild(_focus.requestFocus);
  }

  void _followPages() {
    if (_board.paged) followPages(_board, _size());
  }

  void _closeIfRemoved() {
    if (_board.removed && widget.views.fullBoard.value?.id == widget.view.id) {
      _done();
    }
  }

  @override
  void dispose() {
    widget.views.releaseBoard(widget.view);
    super.dispose();
  }

  void _done() {
    if (_surface.currentState?.finishText() == false) return;
    widget.views.fullBoard.value = null;
  }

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
    if (_board.paged && event is! KeyUpEvent && !textFieldFocused) {
      switch (event.logicalKey) {
        case .arrowDown:
          _show(_page() + 1);
          return .handled;
        case .arrowUp:
          _show(_page() - 1);
          return .handled;
      }
    }
    return _surface.currentState?.key(event) ?? .ignored;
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
        color: paged ? ws.subtle : ws.card,
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Container(
              height: WsMetrics.rowHeader,
              padding: const .only(
                left: WsMetrics.space6,
                right: WsMetrics.space4,
              ),
              decoration: ruledBox(ws, ws.card),
              child: Row(
                children: [
                  SmallIcon(
                    paged ? LucideIcons.file : LucideIcons.presentation,
                    ws.textMuted,
                  ),
                  const SizedBox(width: WsMetrics.space2),
                  Flexible(
                    child: OneLine(
                      _board.title,
                      compactStyle(ws.text, WsMetrics.fwMedium),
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
                    child: DropTarget(
                      enable:
                          _board.takesPictures && DropScope.accepts(context),
                      onDragDone: (details) async {
                        final at = _board.toBoard(details.localPosition);
                        final sources = await droppedSources(
                          widget.views.state,
                          details,
                        );
                        await _board.placeFiles(sources, at);
                      },
                      child: BoardSurface(
                        key: _surface,
                        board: _board,
                        focused: true,
                        onFocus: _focus.requestFocus,
                        onLeave: _done,
                      ),
                    ),
                  ),
                  _boardTools(_board, _size),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
