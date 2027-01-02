import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../editing/line_field.dart' show textFieldFocused;
import '../rust/api/drawing.dart';
import '../rust/third_party/liquid_core.dart' hide Clipboard;
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../theme/theme.dart';
import '../workspace/paste.dart' show writeClipboard;
import 'board.dart';
import 'board_binding.dart';
import 'board_claim.dart';
import 'board_controller.dart';
import 'board_painter.dart';
import 'board_picture.dart';
import 'ink_geometry.dart';
import 'shape_snap.dart';

part 'board_ink.dart';
part 'board_erase.dart';
part 'board_select.dart';

class const BoardSurface({
  super.key,
  required final BoardController board,
  required final bool focused,
  required final VoidCallback onFocus,
  required final VoidCallback onLeave,
}) extends StatefulWidget {
  @override
  State<BoardSurface> createState() => BoardSurfaceState();
}

enum _Drag() {
  none,
  pan,
  ink,
  shape,
  erase,
  loop,
  move,
  resize,
  rotate,
  text,
}

class BoardSurfaceState() extends State<BoardSurface> {
  BoardController get board => widget.board;
  BoardTools get tools => boardTools;

  final _picture = BoardPicture();
  var _draft = Draft.none;
  var _drag = _Drag.none;
  int? _pointer;
  var _rightDown = false;
  Offset _start = .zero;
  Offset _last = .zero;

  final _ink = <InkPoint>[];
  BridgeElement? _snapped;
  Timer? _hold;
  ({List<InkPoint> points, List<BridgeElement> strokes})? _loop;
  Timer? _loopTimer;

  Map<String, BridgeElement> _before = const {};
  Map<String, BridgeElement> _snapshot = const {};
  (List<Offset>, double)? _boxBefore;
  int _corner = 0;

  final _erased = <String>{};
  final _pieces = <String, List<BridgeElement>>{};

  BridgeElement? _text;
  Offset? _hover;
  String? _tapped;
  var _tappedAt = DateTime(0);
  static const _twice = Duration(milliseconds: 400);
  final _typed = TextEditingController();
  final _typing = FocusNode(debugLabel: 'Whiteboard text');

  Size _size = .zero;

  final _placed = ValueNotifier<Offset?>(null);
  var _watched = false;

  Offset? _place() {
    if (!mounted) return null;
    return switch (context.findRenderObject()) {
      final RenderBox box when box.attached => MatrixUtils.getAsTranslation(
        box.getTransformTo(null),
      ),
      _ => null,
    };
  }

  Listenable _moves(BuildContext context) {
    if (!_watched) {
      _watched = true;
      _watchPlace();
    }
    return .merge([_placed, Scrollable.maybeOf(context)?.position]);
  }

  void _watchPlace() => afterBuild(() {
    _watched = !identical(_draft, Draft.none);
    if (!_watched) return;
    _placed.value = _place();
    _watchPlace();
  });

  late final VoidCallback _finished;

  @override
  void initState() {
    super.initState();
    _finished = board.views.state.finishing.addFitting(() {
      if (_pointer != null) _endDrag();
      _settleLoop();
      return finishText();
    }, values: () => [_typed.text]);
    tools.addListener(_toolsChanged);
    _typing.addListener(() {
      if (_typing.hasFocus) return;
      if (finishText() && mounted && widget.focused) widget.onFocus();
    });
  }

  void _toolsChanged() {
    _settleLoop();
    if (tools.tool != .selectText) board.pages?.clearSelection();
    if (tools.tool != .lasso && board.selected.isNotEmpty) {
      if (_drag == _Drag.move ||
          _drag == _Drag.resize ||
          _drag == _Drag.rotate) {
        _endTransform();
      }
      board.select(const {});
    }
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _finished();
    tools.removeListener(_toolsChanged);
    _hold?.cancel();
    _loopTimer?.cancel();
    if (_loop case final loop?) {
      _loop = null;
      unawaited(board.edit(add: loop.strokes));
    }
    if (_held) {
      _held = false;
      board.release();
    }
    final pending = _text;
    if (pending != null) {
      board.editingPage = null;
      _text = null;
      if (_tooLong) {
        final state = board.views.state;
        final text = _typed.text;
        scheduleMicrotask(
          () => state.inform(
            'Whiteboard text exceeded 10,000 characters and was not saved.',
            openLabel: 'Copy text',
            open: () => unawaited(
              writeClipboard(text).catchError(
                (Object error) => state.report('Could not copy text: $error'),
              ),
            ),
          ),
        );
      } else {
        _commitText(pending);
      }
    }
    _typed.dispose();
    _typing.dispose();
    _picture.drop();
    _placed.dispose();
    super.dispose();
  }

  void _down(PointerDownEvent event) {
    if (_pointer != null) return;
    _start = _last = event.localPosition;
    if (event.buttons & kSecondaryMouseButton != 0) {
      _rightDown = true;
      _pointer = event.pointer;
      _drag = _Drag.pan;
      return;
    }
    if (!widget.focused) {
      widget.onFocus();
      return;
    }
    if (_text != null) {
      finishText();
      return;
    }
    _pointer = event.pointer;
    if (HardwareKeyboard.instance.logicalKeysPressed.contains(
      LogicalKeyboardKey.space,
    )) {
      _drag = _Drag.pan;
      return;
    }
    final at = board.toBoard(event.localPosition);
    if (_loop case final loop?) {
      final inside = lassoEncloses([
        for (final point in loop.points) point.offset,
      ], at);
      _settleLoop(select: inside);
      if (inside) return;
    }
    final drawing = switch (tools.tool) {
      .lasso || .eraser || .hand => false,
      _ => true,
    };
    if (board.paged && drawing && board.pageAt(at) == null) {
      _pointer = null;
      return;
    }
    switch (tools.tool) {
      case .pen || .highlighter:
        _startInk(at, event);
      case .shape when tools.shape == .snap:
        _startInk(at, event);
      case .shape:
        _drag = _Drag.shape;
      case .eraser:
        _drag = _Drag.erase;
        _erase(at);
      case .lasso:
        _startLasso(event.localPosition, at);
      case .text:
        _pointer = null;
        _startText(at);
      case .note:
        _pointer = null;
        _startNote(at);
      case .hand:
        _drag = _Drag.pan;
      case .selectText:
        board.pages?.clearSelection();
        _drag = _Drag.text;
    }
    if (_drag != _Drag.none && _drag != _Drag.pan) {
      _held = true;
      board.hold();
    }
  }

  var _held = false;

  void _move(PointerMoveEvent event) {
    if (event.pointer != _pointer) return;
    final at = board.toBoard(event.localPosition);
    final by = event.localPosition - _last;
    _last = event.localPosition;
    switch (_drag) {
      case _Drag.pan:
        board.pan(by);
      case _Drag.ink:
        if (_snapped != null) return;
        if ((event.localPosition - _start).distance > 3) _armHold();
        _ink.add(InkPoint(at.dx, at.dy, _pressure(event)));
        _showInk();
      case _Drag.shape:
        _showDragged(board.toBoard(_start), at);
      case _Drag.erase:
        final from = board.toBoard(event.localPosition - by);
        final steps = math.max(
          1,
          ((at - from).distance / (_eraserRadius / 2)).ceil(),
        );
        for (var step = 1; step <= steps; step++) {
          _erase(Offset.lerp(from, at, step / steps)!);
        }
      case _Drag.loop:
        setState(() => _draft = Draft(loop: [..._draft.loop, at]));
      case _Drag.move:
        _moveSelection(board.toBoard(_start), at);
      case _Drag.resize:
        _resize(at);
      case _Drag.rotate:
        _rotate(board.toBoard(_start), at);
      case _Drag.text:
        unawaited(board.pages?.select(board.toBoard(_start), at));
      case _Drag.none:
        break;
    }
  }

  void _up(PointerEvent event) {
    if (event.pointer != _pointer) return;
    if (event.buttons & kSecondaryMouseButton == 0) _rightDown = false;
    _endDrag();
  }

  void _endDrag() {
    _pointer = null;
    _hold?.cancel();
    final drag = _drag;
    _drag = _Drag.none;
    switch (drag) {
      case _Drag.ink:
        _endInk();
      case _Drag.shape:
        if (_draft.shape case final shape?) unawaited(board.edit(add: [shape]));
      case _Drag.erase:
        _endErase();
      case _Drag.loop:
        _endLasso();
      case _Drag.move || _Drag.resize || _Drag.rotate:
        _endTransform();
      case _Drag.pan || _Drag.none || _Drag.text:
        break;
    }
    if (_held) {
      _held = false;
      board.release();
    }
    if (mounted) setState(() => _draft = Draft.none);
  }

  double _pressure(PointerEvent event) =>
      event.kind == .stylus || event.kind == .invertedStylus
      ? event.pressure.clamp(0.05, 1.0)
      : 0.5;

  void _signal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || board.fixed) return;
    final zooms =
        _rightDown ||
        (widget.focused && HardwareKeyboard.instance.isLeadPressed);
    if (!zooms && !widget.focused) return;
    GestureBinding.instance.pointerSignalResolver.register(event, (event) {
      final scroll = event as PointerScrollEvent;
      if (zooms) {
        board.zoomBy(
          math.exp(-scroll.scrollDelta.dy / 300),
          scroll.localPosition,
        );
      } else {
        board.pan(-scroll.scrollDelta);
      }
    });
  }

  void _armHold() {
    _hold?.cancel();
    _hold = Timer(const Duration(milliseconds: 500), () {
      if (_drag != _Drag.ink || _ink.length < 3 || tools.tool == .highlighter) {
        return;
      }
      final shape = _shapeOf(_ink);
      if (shape == null) return;
      setState(() {
        _snapped = shape;
        _draft = Draft(shape: shape);
      });
    });
  }

  void _holdLoop(List<InkPoint> loop) {
    _loop = (points: loop, strokes: _strokesOf(loop));
    _loopTimer = Timer(const Duration(seconds: 1), _settleLoop);
    setState(
      () => _draft = Draft(
        ink: loop,
        pen: _inkPen,
        color: _inkColor,
        width: _inkWidth,
      ),
    );
  }

  void _settleLoop({bool select = false, bool drop = false}) {
    final loop = _loop;
    if (loop == null) return;
    _loopTimer?.cancel();
    _loop = null;
    if (select) {
      _selectWithin([for (final point in loop.points) point.offset]);
    } else if (!drop) {
      unawaited(board.edit(add: loop.strokes));
    }
    setState(() => _draft = Draft.none);
  }

  void _showInk() => setState(
    () => _draft = Draft(
      ink: [..._ink],
      pen: _inkPen,
      color: _inkColor,
      width: _inkWidth,
    ),
  );

  void _showDragged(Offset from, Offset to) =>
      setState(() => _draft = Draft(shape: _dragShape(from, to)));

  void _erase(Offset at) {
    final radius = _eraserRadius;
    final changed = _sweep(at);
    setState(() => _draft = Draft(eraser: at, eraserRadius: radius));
    if (changed) board.notifyListeners();
  }

  int _localIds = 0;

  void _startLasso(Offset view, Offset at) {
    final note = _hitOf(.note, at);
    if (note != null) {
      final now = DateTime.now();
      final again = _tapped == note.id && now.difference(_tappedAt) < _twice;
      _tapped = again ? null : note.id;
      _tappedAt = now;
      if (again) return _typeIn(note);
    }
    if (_grab(view, at)) return;
    _drag = _Drag.loop;
    setState(() => _draft = Draft(loop: [at]));
  }

  BridgeElement? _hitOf(BridgeElementKind kind, Offset at) => board
      .elements
      .reversed
      .where(
        (element) =>
            isStored(element) &&
            element.kind == kind &&
            touches(element, board.cache, at, 2 / board.zoom),
      )
      .firstOrNull;

  void _startText(Offset at) {
    final shape = centreShapeAt(board.elements, at)?.id;
    final label = shape == null
        ? null
        : board.elements.where((e) => e.binding.centredIn == shape).firstOrNull;
    _typeIn(
      _hitOf(.text, at) ??
          label ??
          newElement(
            .text,
            frame: .fromLTWH(at.dx, at.dy - 12, textWidth, 30),
            color: tools.colorOf(.text),
            width: tools.widthOf(.text),
            binding: BridgeBinding(centredIn: shape),
          ),
    );
  }

  void _startNote(Offset at) {
    _typeIn(
      _hitOf(.note, at) ??
          newElement(
            .note,
            frame: .fromLTWH(at.dx, at.dy, noteSide, noteSide),
            color: tools.colorOf(.note),
            width: 1,
          ),
    );
  }

  void _typeIn(BridgeElement element) {
    setState(() {
      _text = element;
      if (board.paged && element.id != null) {
        board.editingPage = element.docPage;
      }
      _typed.text = element.text;
    });
    afterBuild(_typing.requestFocus);
  }

  bool get _tooLong => _typed.text.trimRight().runes.length > 10000;

  bool finishText() {
    final element = _text;
    if (element == null) return true;
    if (_tooLong) {
      board.views.state.report(
        'Notes and text boxes can contain up to 10,000 characters.',
      );
      afterBuild(_typing.requestFocus);
      return false;
    }
    board.editingPage = null;
    setState(() => _text = null);
    _commitText(element);
    return true;
  }

  void _commitText(BridgeElement element) {
    final text = _typed.text.trimRight();
    if (element.id != null) {
      if (text == element.text) return;
      final current = board.current(element.id!);
      if (current == null || current.text != element.text) {
        board.views.state.report(
          'The text changed or was removed. Reopen it to edit.',
        );
        return;
      }
      element = current;
    }
    if (element.kind == .text && text.isEmpty) {
      if (element.id case final id?) unawaited(board.edit(remove: [id]));
      return;
    }
    final frame = element.kind == .note
        ? frameOf(element)
        : BoardPainter.textFrame(board, element, text, element.width);
    if (element.id == null) {
      final added = copyElement(
        element,
        x: frame.left,
        y: frame.top,
        h: frame.height,
        text: text,
      );
      unawaited(board.edit(add: [added]));
    } else {
      final change = changeOf(element, frame: frame, text: text);
      unawaited(board.edit(change: [change]));
    }
  }

  KeyEventResult key(KeyEvent event) {
    if (_text != null) {
      if (event is KeyDownEvent && event.logicalKey == .escape) {
        if (finishText()) widget.onFocus();
        return .handled;
      }
      return .ignored;
    }
    if (textFieldFocused) return .ignored;
    if (event.logicalKey == .space) {
      return .handled;
    }
    if (event is KeyUpEvent) return .ignored;
    if (isPaste(event) && board.takesPictures) {
      unawaited(board.pasteFiles(_pointAt()));
      return .handled;
    }
    final keys = HardwareKeyboard.instance;
    final meta = keys.isLeadPressed;
    switch (event.logicalKey) {
      case .escape:
        if (board.selected.isNotEmpty) {
          board.select(const {});
        } else {
          widget.onLeave();
        }
      case .backspace || .delete when board.selected.isNotEmpty:
        unawaited(board.edit(remove: [...board.selected]));
      case .keyC when meta && tools.tool == .selectText:
        final text = board.pages?.selectedText ?? '';
        if (text.isNotEmpty) {
          unawaited(Clipboard.setData(ClipboardData(text: text)));
        }
      case .keyA when meta && !keys.isShiftPressed:
        tools.tool = .lasso;
        board.select({
          for (final element in board.elements)
            if (isStored(element)) element.id!,
        });
      case .keyZ when meta && !keys.isShiftPressed && _loop != null:
        _settleLoop(drop: true);
      case .digit0 when meta:
        board.zoomTo(1, _size);
      case .digit1 when keys.isShiftPressed:
        board.fit(_size);
      case _ when meta || keys.isOtherLeadPressed || keys.isAltPressed:
        return .ignored;
      case .keyV:
        tools.tool = .lasso;
      case .keyP:
        tools.tool = .pen;
      case .keyM:
        tools.tool = .highlighter;
      case .keyE:
        tools.tool = .eraser;
      case .keyS:
        tools.tool = .shape;
      case .keyT:
        tools.tool = .text;
      case .keyN:
        tools.tool = .note;
      case .keyH:
        tools.tool = .hand;
      case .keyR:
        _shape(.rectangle);
      case .keyO:
        _shape(.ellipse);
      case .keyL:
        _shape(.line);
      case .keyA:
        _shape(.arrow);
      default:
        return .ignored;
    }
    return .handled;
  }

  Offset _pointAt() => board.toBoard(_hover ?? _size.center(.zero));

  void _shape(ShapeKind kind) => tools.update(() {
    tools.shape = kind;
    tools.tool = .shape;
  });

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final text = _text;
    return LayoutBuilder(
      builder: (context, constraints) {
        _size = constraints.biggest;
        return Stack(
          children: [
            Positioned.fill(
              child: RawGestureDetector(
                gestures: {
                  BoardClaim: GestureRecognizerFactoryWithHandlers<BoardClaim>(
                    () => BoardClaim(),
                    (claim) => claim
                      ..claims = ((event) =>
                          widget.focused ||
                          event.buttons & kSecondaryMouseButton != 0)
                      ..panZooms = !board.fixed
                      ..onPanZoom = (pan, scale, focal) {
                        board.pan(pan);
                        if (scale != 1) board.zoomBy(scale, focal);
                      },
                  ),
                },
                child: Listener(
                  onPointerDown: _down,
                  onPointerMove: _move,
                  onPointerUp: _up,
                  onPointerCancel: _up,
                  onPointerSignal: _signal,
                  child: MouseRegion(
                    onHover: (event) => _hover = event.localPosition,
                    onExit: (_) => _hover = null,
                    cursor: !widget.focused || tools.tool == .lasso
                        ? .defer
                        : tools.tool == .hand
                        ? SystemMouseCursors.grab
                        : tools.tool == .selectText
                        ? SystemMouseCursors.text
                        : SystemMouseCursors.precise,
                    child: RepaintBoundary(
                      child: CustomPaint(
                        key: const Key('whiteboard canvas'),
                        size: .infinite,
                        painter: BoardPainter(
                          board: board,
                          ws: ws,
                          draft: _draft,
                          hidden: const {},
                          editing: text?.id,
                          dots: widget.focused && !board.paged,
                          pixelRatio: MediaQuery.devicePixelRatioOf(context),
                          kept: _picture,
                          place: _place,
                          moved: board.paged || identical(_draft, Draft.none)
                              ? null
                              : _moves(context),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            if (text != null) _textEditor(context, text),
            if (!board.paged &&
                board.loaded &&
                board.elements.isEmpty &&
                widget.focused)
              Positioned(
                left: 12,
                top: 10,
                child: IgnorePointer(
                  child: Text(
                    'Draw with the pen, or choose a tool below',
                    style: smallStyle(ws.textFaint),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _textEditor(BuildContext context, BridgeElement element) {
    final ws = context.ws;
    final at = board.toView(Offset(element.x, element.y));
    final note = element.kind == .note;
    return Positioned(
      left: at.dx,
      top: at.dy,
      child: Transform.scale(
        scale: board.zoom,
        alignment: .topLeft,
        child: ValueListenableBuilder(
          valueListenable: _typed,
          builder: (context, value, _) {
            final style = note
                ? boardTextStyle(
                    noteFontSize(
                      value.text,
                      element.w,
                      element.h,
                      board.handDrawn,
                    ),
                    ws.text,
                    board.handDrawn,
                  )
                : BoardPainter.textStyle(
                    element.width,
                    inkColor(ws, element.color),
                    board.handDrawn,
                  );
            final field = TextField(
              key: const Key('whiteboard text'),
              controller: _typed,
              focusNode: _typing,
              maxLines: null,
              style: style,
              cursorColor: style.color,
              decoration: const .collapsed(hintText: null),
              onTapOutside: (_) => _typing.unfocus(),
              onEditingComplete: _typing.unfocus,
            );
            if (!note) return SizedBox(width: element.w, child: field);
            return Container(
              width: element.w,
              height: element.h,
              padding: const .all(notePadding),
              decoration: roundedBox(noteColor(ws, element.color)),
              child: field,
            );
          },
        ),
      ),
    );
  }
}
