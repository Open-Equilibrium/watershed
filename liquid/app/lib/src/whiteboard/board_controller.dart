import 'dart:async';
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart';

import '../rust/api/drawing.dart';
import '../rust/api/media.dart';
import '../rust/api/workspace.dart';
import '../workspace/follow.dart';
import '../workspace/media_block.dart';
import '../workspace/page_views.dart';
import '../workspace/paste.dart';
import '../workspace/workspace_state.dart';
import 'board.dart';
import 'board_binding.dart';
import 'document_pages.dart';

enum BoardTool {
  lasso,
  pen,
  highlighter,
  eraser,
  shape,
  text,
  note,
  hand,
  selectText,
}

enum ShapeKind { snap, rectangle, ellipse, line, arrow }

class BoardTools extends ChangeNotifier {
  BoardTool _tool = BoardTool.pen;
  BoardTool get tool => _tool;
  set tool(BoardTool tool) => _set(() => _tool = tool);

  BridgePen pen = BridgePen.fountain;
  ShapeKind shape = ShapeKind.snap;

  bool wholeEraser = false;

  bool highlighterOnly = false;

  final colors = <BoardTool, String>{
    BoardTool.pen: InkName.data3,
    BoardTool.highlighter: InkName.yellow,
    BoardTool.shape: InkName.data2,
    BoardTool.text: InkName.text,
    BoardTool.note: InkName.yellow,
  };
  final widths = <BoardTool, int>{
    BoardTool.pen: 1,
    BoardTool.highlighter: 1,
    BoardTool.shape: 1,
    BoardTool.text: 1,
    BoardTool.eraser: 1,
  };

  final customInks = <BoardTool, String>{};

  Future<void> Function(Map<String, Object?> json)? saveTo;

  String colorOf(BoardTool tool) => colors[tool] ?? InkName.text;
  int widthOf(BoardTool tool) => widths[tool] ?? 1;

  void keepInk(BoardTool tool, String color) {
    customInks[tool] = color;
    update(() => colors[tool] = color);
    unawaited(saveTo?.call(toJson()));
  }

  Map<String, Object?> toJson() => {
    'custom': {
      for (final entry in customInks.entries) entry.key.name: entry.value,
    },
  };

  void restore(Map<String, Object?> json) {
    customInks.clear();
    final custom = json['custom'];
    if (custom is Map<String, Object?>) {
      for (final tool in BoardTool.values) {
        if (custom[tool.name] case final String color when isHexInk(color)) {
          customInks[tool] = color;
        }
      }
    }
    notifyListeners();
  }

  void update(VoidCallback change) => _set(change);

  void _set(VoidCallback change) {
    change();
    notifyListeners();
  }
}

final boardTools = BoardTools();

class BoardController extends ChangeNotifier {
  BoardController(this.views, this.view) {
    _followed = follow(
      _state.workspace,
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: views.page,
        block: view.block,
      ),
    ).listen((_) => unawaited(read()), onError: _report);
  }

  final PageViews views;
  final BridgeView view;
  final cache = BoardCache();

  WorkspaceState get _state => views.state;

  StreamSubscription<BridgeChange>? _followed;

  List<BridgeElement> elements = const [];
  BridgeDrawingStyle style = BridgeDrawingStyle.handDrawn;
  bool loaded = false;

  Offset origin = boardOrigin;
  double zoom = 1;

  static const minZoom = 0.1;
  static const maxZoom = 4.0;

  Set<String> selected = const {};

  int _writing = 0;

  int _holds = 0;
  var _heldRead = false;

  void hold() => _holds++;

  void release() {
    if (_holds > 0) _holds--;
    if (_holds == 0 && _heldRead) {
      _heldRead = false;
      if (_writing == 0) unawaited(read());
    }
  }

  int _reads = 0;
  var _disposed = false;

  final _pictures = <String, Image>{};
  final _asked = <String>{};

  bool get pictures => view.kind == BridgeBlockKind.whiteboard;

  Image? pictureOf(BridgeMedia media) => _pictures[media.attachment];

  Future<Image?> loadPicture(BridgeMedia media) async {
    final held = _pictures[media.attachment];
    if (held != null ||
        media.size > maxShown ||
        !_asked.add(media.attachment)) {
      return held;
    }
    try {
      final bytes = await _state.workspace.readAttachment(
        attachment: media.attachment,
      );
      final codec = await instantiateImageCodec(bytes);
      final frame = await codec.getNextFrame();
      codec.dispose();
      if (_disposed) {
        frame.image.dispose();
        return null;
      }
      _pictures[media.attachment] = frame.image;
      notifyListeners();
      return frame.image;
    } on Object catch (_) {
      return null;
    }
  }

  Future<void> placeFiles(List<MediaSource> sources, Offset at) async {
    bool picture(MediaSource source) =>
        mediaTypeOf(source.name).startsWith('image/');
    final others = [
      for (final source in sources)
        if (!picture(source)) source,
    ];
    if (others.isNotEmpty) {
      unawaited(addMedia(views, others, after: view.id));
    }
    final files = await attachAll(_state, [
      for (final source in sources)
        if (picture(source)) source,
    ]);
    final added = <BridgeElement>[];
    for (final (index, file) in files.indexed) {
      final natural = await loadPicture(file);
      final size = natural == null
          ? const Size(320, 240)
          : _fitted(Size(natural.width.toDouble(), natural.height.toDouble()));
      final shift = 24.0 * index;
      added.add(
        newElement(
          BridgeElementKind.image,
          frame: Rect.fromLTWH(
            at.dx + shift,
            at.dy + shift,
            size.width,
            size.height,
          ),
          color: InkName.text,
          width: 1,
          media: file,
        ),
      );
    }
    if (added.isNotEmpty) await edit(add: added);
  }

  Future<void> pasteFiles(Offset at) async {
    final Pasted pasted;
    try {
      pasted = await readClipboard();
    } on Object catch (error) {
      _state.report('Liquid could not read the clipboard: $error');
      return;
    }
    final sources = switch (pasted.image) {
      final image? => [MediaSource.bytes('Pasted image.png', image)],
      _ => await sourcesOfPaths(pasted.files, _state.report),
    };
    if (sources.isNotEmpty) await placeFiles(sources, at);
  }

  static Size _fitted(Size natural) {
    final scale = math.min(
      1.0,
      pictureSide / math.max(natural.width, natural.height),
    );
    return Size(natural.width * scale, natural.height * scale);
  }

  bool get handDrawn => style == BridgeDrawingStyle.handDrawn;

  void _report(Object error) => _state.report('$error');

  Future<void> read() async {
    final asked = ++_reads;
    final writing = _writing;
    try {
      final (start, count) = paged ? window : (0, 1);
      final answer = await _state.read(
        query(
          BridgeQueryKind.drawing,
          page: views.page,
          block: view.block,
          start: start,
          limit: count,
        ),
      );
      if (_disposed || asked != _reads || writing != _writing) return;
      if (_holds > 0) {
        _heldRead = true;
        return;
      }
      final board = answer.drawing;
      if (board == null) {
        if (views.fullBoard.value?.view.id == view.id) {
          views.fullBoard.value = null;
        }
        return;
      }
      elements = settled([
        for (final element in board.elements) ?_onBoard(element),
      ]);
      for (final element in elements) {
        if (element.media case final media?) unawaited(loadPicture(media));
      }
      style = board.style;
      loaded = true;
      selected = {
        for (final element in elements)
          if (selected.contains(element.id)) element.id!,
      };
      cache.keepOnly([for (final element in elements) element.id ?? '']);
      notifyListeners();
    } on Object catch (error) {
      if (!_disposed) _report(error);
    }
  }

  Future<void> edit({
    List<BridgeElement> add = const [],
    List<BridgeElementChange> change = const [],
    List<String> remove = const [],
  }) async {
    if (add.isEmpty && change.isEmpty && remove.isEmpty) return;
    if (paged) {
      final moved = <BridgeElementChange>[];
      for (final changed in change) {
        final element = elements
            .where((shown) => shown.id == changed.id)
            .firstOrNull;
        final center = Rect.fromLTWH(
          changed.x,
          changed.y,
          changed.w,
          changed.h,
        ).center;
        if (element != null &&
            isStored(element) &&
            _nearestPage(center) != element.docPage) {
          moved.add(changed);
        }
      }
      if (moved.isNotEmpty) {
        final ids = {for (final changed in moved) changed.id};
        final byId = {for (final element in elements) element.id: element};
        add = [
          ...add,
          for (final changed in moved)
            _fresh(_applied(byId[changed.id]!, changed)),
        ];
        change = [
          for (final changed in change)
            if (!ids.contains(changed.id)) changed,
        ];
        remove = [...remove, ...ids];
      }
    }
    final removed = remove.toSet();
    final changes = {for (final changed in change) changed.id: changed};
    elements = [
      for (final element in elements)
        if (!removed.contains(element.id))
          if (changes[element.id] case final changed?)
            _applied(element, changed)
          else
            element,
      for (final element in add)
        _applied(
          element,
          BridgeElementChange(
            id: '$pendingPrefix${_pending++}',
            x: element.x,
            y: element.y,
            w: element.w,
            h: element.h,
            rotation: element.rotation,
            color: element.color,
            width: element.width,
            binding: element.binding,
          ),
          id: true,
        ),
    ];
    elements = settled(elements);
    selected = selected.difference(removed);
    notifyListeners();
    _writing++;
    try {
      await views.write(
        mutation(
          BridgeMutationKind.editDrawing,
          page: views.page,
          block: view.block,
          drawing: BridgeDrawingEdit(
            add: [for (final element in add) _onPage(element)],
            change: [for (final changed in change) _changeOnPage(changed)],
            remove: remove,
          ),
        ),
        [view.block],
      );
    } on Object catch (_) {
    } finally {
      _writing--;
      if (!_disposed) unawaited(read());
    }
  }

  int _pending = 0;

  List<Rect> sheets = const [];

  String title = 'Whiteboard';

  bool fixed = false;

  DocumentPages? get pages => _pages;
  DocumentPages? _pages;
  set pages(DocumentPages? pages) {
    _pages?.close();
    _pages = pages;
    sheets = pages?.sheets ?? const [];
    notifyListeners();
  }

  bool get paged => sheets.isNotEmpty;

  (int, int) window = (0, 1);

  void showPages(int first, int count) {
    if (window == (first, count)) return;
    window = (first, count);
    unawaited(read());
  }

  int? pageAt(Offset at) {
    for (final (index, sheet) in sheets.indexed) {
      if (sheet.contains(at)) return index;
    }
    return null;
  }

  int _nearestPage(Offset at) => DocumentPages.nearest(sheets, at);

  BridgeElement? _onBoard(BridgeElement element) {
    if (!paged) return element;
    if (element.docPage >= sheets.length) return null;
    final at = sheets[element.docPage].topLeft;
    return _moved(element, at, element.docPage);
  }

  BridgeElement _onPage(BridgeElement element) {
    if (!paged) return element;
    final page = _nearestPage(frameOf(element).center);
    return _moved(element, -sheets[page].topLeft, page);
  }

  BridgeElementChange _changeOnPage(BridgeElementChange change) {
    if (!paged) return change;
    final element = elements
        .where((shown) => shown.id == change.id)
        .firstOrNull;
    final page = element?.docPage ?? 0;
    final at = page < sheets.length ? sheets[page].topLeft : Offset.zero;
    return BridgeElementChange(
      id: change.id,
      x: change.x - at.dx,
      y: change.y - at.dy,
      w: change.w,
      h: change.h,
      rotation: change.rotation,
      color: change.color,
      width: change.width,
      text: change.text,
      arrowhead: change.arrowhead,
      binding: change.binding,
    );
  }

  static BridgeElement _fresh(BridgeElement element) => copyElement(element);

  static BridgeElement _moved(BridgeElement element, Offset by, int page) =>
      copyElement(
        element,
        id: element.id,
        x: element.x + by.dx,
        y: element.y + by.dy,
        docPage: page,
      );

  static BridgeElement _applied(
    BridgeElement element,
    BridgeElementChange c, {
    bool id = false,
  }) => copyElement(
    element,
    id: id ? c.id : element.id,
    x: c.x,
    y: c.y,
    w: c.w,
    h: c.h,
    rotation: c.rotation,
    color: c.color,
    width: c.width,
    arrowhead: c.arrowhead,
    text: c.text,
    binding: c.binding,
  );

  Future<void> toggleStyle() async {
    final next = handDrawn
        ? BridgeDrawingStyle.clean
        : BridgeDrawingStyle.handDrawn;
    style = next;
    notifyListeners();
    _writing++;
    try {
      await views.write(
        mutation(
          BridgeMutationKind.setDrawingStyle,
          page: views.page,
          block: view.block,
          drawingStyle: next,
        ),
        [view.block],
      );
    } on Object catch (_) {
    } finally {
      _writing--;
      if (!_disposed) unawaited(read());
    }
  }

  void select(Set<String> ids) {
    selected = ids;
    notifyListeners();
  }

  List<BridgeElement> get selection => [
    for (final element in elements)
      if (selected.contains(element.id)) element,
  ];

  Offset toBoard(Offset local) => origin + local / zoom;

  Offset toView(Offset board) => (board - origin) * zoom;

  void pan(Offset by) {
    if (fixed) return;
    origin -= by / zoom;
    notifyListeners();
  }

  void zoomBy(double factor, Offset focus) {
    if (fixed) return;
    final at = toBoard(focus);
    zoom = (zoom * factor).clamp(minZoom, maxZoom);
    origin = at - focus / zoom;
    notifyListeners();
  }

  void zoomTo(double value, Size view) =>
      zoomBy(value / zoom, view.center(Offset.zero));

  void fit(Size size) {
    if (elements.isEmpty || size.isEmpty) {
      origin = boardOrigin;
      zoom = 1;
    } else {
      var bounds = boundsOf(elements.first);
      for (final element in elements.skip(1)) {
        bounds = bounds.expandToInclude(boundsOf(element));
      }
      bounds = bounds.inflate(24);
      zoom = math
          .min(size.width / bounds.width, size.height / bounds.height)
          .clamp(minZoom, 1.0);
      origin = bounds.center - size.center(Offset.zero) / zoom;
    }
    notifyListeners();
  }

  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    for (final picture in _pictures.values) {
      picture.dispose();
    }
    _pages?.close();
    unawaited(_followed?.cancel());
    super.dispose();
  }
}
