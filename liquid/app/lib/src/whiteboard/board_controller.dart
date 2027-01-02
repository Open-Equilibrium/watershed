import 'dart:async';
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart';

import '../media_type.dart';
import '../rust/api/drawing.dart';
import '../rust/api/media.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../workspace/block_insert.dart';
import '../workspace/page_block.dart';
import '../workspace/media_block.dart';
import '../workspace/page_views.dart';
import '../workspace/paste.dart';
import '../workspace/workspace_state.dart';
import 'board.dart';
import 'board_binding.dart';
import 'document_pages.dart';
import 'drawn_images.dart';

enum BoardTool() {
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

enum ShapeKind() {
  snap,
  rectangle,
  ellipse,
  line,
  arrow,
}

class BoardTools() extends ChangeNotifier {
  BoardTool _tool = .pen;
  BoardTool get tool => _tool;
  set tool(BoardTool tool) => _set(() => _tool = tool);

  Pen pen = .fountain;
  ShapeKind shape = .snap;

  bool wholeEraser = false;

  bool highlighterOnly = false;

  final colors = <BoardTool, String>{
    .pen: InkName.data3,
    .highlighter: InkName.yellow,
    .shape: InkName.data2,
    .text: InkName.text,
    .note: InkName.yellow,
  };
  final widths = <BoardTool, int>{
    .pen: 1,
    .highlighter: 1,
    .shape: 1,
    .text: 1,
    .eraser: 1,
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

Future<BridgeDrawing?> readDrawing(
  PageViews views,
  BridgeView view, [
  int start = 0,
  int end = 1,
  ValueChanged<int>? onVersion,
]) async {
  final elements = <BridgeElement>[];
  BridgeDrawing? drawing;
  for (var next = start; next < end;) {
    final answer = await views.state.read(
      query(
        .drawing,
        page: views.page,
        block: view.block,
        start: next,
        limit: end - next,
      ),
    );
    if (next == start) onVersion?.call(answer.drawnFrom.single.seq + 1);
    drawing = answer.drawing;
    if (drawing == null || answer.count <= next) break;
    elements.addAll(drawing.elements);
    next = answer.count;
  }
  return drawing == null
      ? null
      : BridgeDrawing(style: drawing.style, elements: elements);
}

class BoardController(final PageViews views, final BridgeView view)
    extends ChangeNotifier {
  this {
    _followed = BlockWatch(views, view.block, read, _report);
  }

  final cache = BoardCache();

  WorkspaceState get _state => views.state;

  late final BlockWatch _followed;

  List<BridgeElement> _written = const [];
  List<BridgeElement> _shown = const [];

  List<BridgeElement> get elements => _shown;

  BridgeElement? current(String id) =>
      elements.where((element) => element.id == id).firstOrNull;

  set elements(List<BridgeElement> next) {
    final written = Map<BridgeElement, BridgeElement>.identity()
      ..addEntries([
        for (final (at, element) in _shown.indexed)
          MapEntry(element, _written[at]),
      ]);
    _write([for (final element in next) written[element] ?? element]);
  }

  void _write(List<BridgeElement> written) {
    _written = written;
    _shown = settled(written);
  }

  void preview(Map<String, BridgeElement> moved) {
    _shown = settled([
      for (final element in _written) moved[element.id] ?? element,
    ]);
    notifyListeners();
  }

  DrawingStyle style = .handDrawn;
  bool loaded = false;
  bool removed = false;

  Offset origin = boardOrigin;
  double zoom = 1;

  static const minZoom = 0.1;
  static const maxZoom = 4.0;

  Set<String> selected = const {};

  int _holds = 0;
  var _heldRead = false;

  void hold() => _holds++;

  void release() {
    if (_holds > 0) _holds--;
    if (_holds == 0 && _heldRead) {
      _heldRead = false;
      if (views.pending(view.block) == 0) unawaited(read());
    }
  }

  int _reads = 0;
  int _version = 0;
  var _disposed = false;

  late final pictures = DrawnImages<BridgeMedia>(
    draw: _picture,
    onDrawn: notifyListeners,
  );

  bool get takesPictures => view.kind == .whiteboard;

  Future<T?> _encoded<T>(
    BridgeMedia media,
    Future<T> Function(ImageDescriptor) read,
  ) async {
    if (media.size > maxShown) return null;
    final buffer = await ImmutableBuffer.fromUint8List(
      await _state.workspace.readAttachment(attachment: media.attachment),
    );
    final picture = await ImageDescriptor.encoded(buffer);
    try {
      return await read(picture);
    } finally {
      picture.dispose();
      buffer.dispose();
    }
  }

  Future<Image?> _picture(BridgeMedia media, int width) =>
      _encoded(media, (picture) async {
        final codec = await picture.instantiateCodec(
          targetWidth: math.min(width, picture.width),
        );
        final frame = await codec.getNextFrame();
        codec.dispose();
        return frame.image;
      });

  Future<Size?> _naturalSize(BridgeMedia media) async {
    try {
      return await _encoded(
        media,
        (picture) async =>
            Size(picture.width.toDouble(), picture.height.toDouble()),
      );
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
      unawaited(addMedia(BlockInsertion(views, view.id), others));
    }
    final files = await attachAll(_state, [
      for (final source in sources)
        if (picture(source)) source,
    ]);
    final added = <BridgeElement>[];
    for (final (index, file) in files.indexed) {
      final natural = await _naturalSize(file);
      final size = natural == null ? const Size(320, 240) : _fitted(natural);
      final shift = 24.0 * index;
      added.add(
        newElement(
          .image,
          frame: .fromLTWH(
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
    if (pasted.skippedNotice case final told?) _state.report(told);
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

  bool get handDrawn => style == .handDrawn;

  void _report(Object error) => _state.report('$error');

  Future<void> read() async {
    final asked = ++_reads;
    final sent = views.sent(view.block);
    final announced = _followed.seen.announced;
    try {
      final (start, count) = paged ? window : (0, 1);
      late final int version;
      final board = await readDrawing(
        views,
        view,
        start,
        start + count,
        (value) => version = value,
      );
      if (_disposed || asked != _reads) return;
      final pending = views.pending(view.block) > 0;
      if (pending || sent != views.sent(view.block)) {
        _followed.seen.forget();
        if (!pending) unawaited(read());
        return;
      }
      if (_holds > 0) {
        _heldRead = true;
        return;
      }
      if (board == null) {
        removed = true;
        notifyListeners();
        return;
      }
      _version = version;
      _followed.seen.shows(announced);
      removed = false;
      _write([for (final element in board.elements) ?_onBoard(element)]);
      style = board.style;
      loaded = true;
      selected = {
        for (final element in elements)
          if (selected.contains(element.id)) element.id!,
      };
      _trimCache();
      notifyListeners();
    } on Object catch (error) {
      if (!_disposed) _report(error);
    }
  }

  final _drawingWrites = <Future<BridgeApplied>>{};

  Future<BridgeDrawing?> forExport() async {
    await Future.wait(_drawingWrites);
    return readDrawing(views, view, 0, maxDocPages);
  }

  Future<void> edit({
    List<BridgeElement> add = const [],
    List<BridgeElementChange> change = const [],
    List<String> remove = const [],
  }) async {
    if (add.isEmpty && change.isEmpty && remove.isEmpty) return;
    final guard = change.isNotEmpty || remove.isNotEmpty;
    if (paged) {
      final moved = <BridgeElementChange>[];
      for (final changed in change) {
        final element = current(changed.id);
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
    final pending = [for (final _ in add) '$pendingPrefix${_pending++}'];
    final fresh = {
      for (final (at, element) in add.indexed)
        element.id ?? pending[at]: copyElement(element, id: pending[at]),
    };
    _write([
      for (final element in _written)
        if (fresh.remove(element.id) case final piece?)
          piece
        else if (!removed.contains(element.id))
          if (changes[element.id] case final changed?)
            _applied(element, changed)
          else
            element,
      ...fresh.values,
    ]);
    selected = selected.difference(removed);
    notifyListeners();
    final drawing = BridgeDrawingEdit(
      add: [for (final element in add) _onPage(element)],
      change: [for (final changed in change) _changeOnPage(changed)],
      remove: remove,
    );
    hold();
    final writing = _state.turn(() async {
      final result = await views.write(
        mutation(
          .editDrawing,
          version: guard ? _version : 0,
          page: views.page,
          block: view.block,
          drawing: drawing,
        ),
        [view.block],
        inTurn: true,
        shownIn: paged ? null : _followed.seen,
      );
      _version++;
      return result;
    });
    _drawingWrites.add(writing);
    try {
      final applied = await writing;
      if (!_disposed) _stored(pending, applied.elements);
    } on Object catch (_) {
    } finally {
      _drawingWrites.remove(writing);
      if (!_disposed) release();
    }
  }

  void _trimCache() =>
      cache.keepOnly([for (final element in elements) element.id ?? '']);

  void _stored(List<String> pending, List<String> stored) {
    final ids = {
      for (final (at, id) in stored.indexed)
        if (at < pending.length) pending[at]: id,
    };
    _write([
      for (final element in _written)
        if (ids[element.id] case final id?)
          copyElement(element, id: id)
        else
          element,
    ]);
    cache.renamed(ids);
    _trimCache();
    if (ids.isNotEmpty) notifyListeners();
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
    final element = current(change.id);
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

  static BridgeElement _applied(BridgeElement element, BridgeElementChange c) =>
      copyElement(
        element,
        id: element.id,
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
    final next = handDrawn ? DrawingStyle.clean : DrawingStyle.handDrawn;
    style = next;
    notifyListeners();
    try {
      await views.write(
        mutation(
          .setDrawingStyle,
          page: views.page,
          block: view.block,
          drawingStyle: next,
        ),
        [view.block],
        shownIn: _followed.seen,
      );
      _version++;
    } on Object catch (_) {}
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
      zoomBy(value / zoom, view.center(.zero));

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
      origin = bounds.center - size.center(.zero) / zoom;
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
    pictures.close();
    _pages?.close();
    _followed.dispose();
    super.dispose();
  }
}
