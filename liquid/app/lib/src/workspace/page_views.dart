import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/section.dart' show BridgeSectionEdit;
import '../rust/api/workspace.dart';
import '../whiteboard/board_controller.dart';
import '../whiteboard/drawn_images.dart';
import '../menu.dart';
import 'follow.dart';
import 'comments.dart';
import 'section/section_editor.dart' show SectionEditorState, SectionMarkdown;
import 'section/section_model.dart' show SectionModel;
import 'section/page_outline.dart';
import 'media_block.dart';
import 'page_find.dart';
import 'paste.dart';
import 'row_picks.dart' show PicksOnPage;
import '../rust/api/database.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

const caretEnd = 1 << 30;

typedef PastePoint = (SectionEditorState, TextEditingValue, int);

typedef BlockRange = ({String anchor, String extent});

@immutable
class const Caret(
  final String view,
  final int offset, {
  final BridgeBlockKind kind = .section,
  final String? mention,
  final String? select,
  final BridgeHeading? heading,
});

abstract interface class CaretRect() {
  Rect? caretRect();
}

abstract interface class ParagraphTail() {
  bool tailParagraph();
}

Rect? editableCaretRect(GlobalKey field, TextEditingController text) {
  if (_laidOutEditable(field) case final editable?) {
    final local = _localCaret(editable, text);
    return .fromPoints(
      editable.localToGlobal(local.topLeft),
      editable.localToGlobal(local.bottomRight),
    );
  }
  return null;
}

RenderEditable? _laidOutEditable(GlobalKey field) {
  final editable = _renderEditable(field.currentContext?.findRenderObject());
  return editable != null && editable.attached && editable.hasSize
      ? editable
      : null;
}

Rect _localCaret(RenderEditable editable, TextEditingController text) {
  final at = text.selection.extentOffset.clamp(0, text.text.length);
  return editable.getLocalRectForCaret(TextPosition(offset: at));
}

RenderEditable? _renderEditable(RenderObject? node) {
  if (node is RenderEditable) return node;
  RenderEditable? found;
  node?.visitChildren((child) {
    found ??= _renderEditable(child);
  });
  return found;
}

const keptViewWindows = 10;

class PageViews(final WorkspaceState state, final String page)
    extends ChangeNotifier {
  this {
    _views.addListener(_viewsChanged);
    _seek.addListener(_landSeek);
    state.reveal.addListener(_offerReveal);
    _offerReveal();
  }

  PageComments? comments;
  VoidCallback? enterTitle;

  static void show(BuildContext block) {
    for (final edge in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    ]) {
      unawaited(Scrollable.ensureVisible(block, alignmentPolicy: edge));
    }
  }

  VoidCallback? _step;

  bool adjacent(int index, int by) {
    final source = peek(index)?.id;
    final target = index + by;
    if (source == null || target < 0 || target >= (count ?? 0)) return false;
    final view = at(target);
    if (view == null) {
      _step = () {
        _step = null;
        if (peek(index)?.id == source) adjacent(index, by);
      };
    } else if (takesCaret(view)) {
      moveCaret(Caret(view.id, by < 0 ? caretEnd : 0, kind: view.kind));
    } else {
      clearPending();
      outline.land(null);
      _caretSerial++;
      enterBlock.value = view.id;
    }
    return true;
  }

  late final _views = WindowedList<BridgeView, bool>(
    (start, limit) async {
      if (state.unsaved.holds(page)) return (0, false, const <BridgeView>[]);
      final answer = await state.read(
        query(.views, page: page, start: start, limit: limit),
      );
      if (!answer.arranged) await _readFloors(start, answer.views);
      return (answer.count, answer.arranged, answer.views);
    },
    _report,
    kept: keptViewWindows,
  );

  final _floors = <String, Size>{};
  final _floorsKept = <String, Size>{};
  Timer? _keepFloors;

  Size? floorOf(String view) => _floors[view];

  double? measuredTop(int index) {
    final heights = <double?>[
      for (var at = 0; at < index; at++)
        switch (peek(at)) {
          final view? => floorOf(view.id)?.height,
          null => null,
        },
    ];
    final known = heights.whereType<double>();
    if (known.isEmpty) return null;
    final average = known.reduce((sum, height) => sum + height) / known.length;
    return heights.fold<double>(0, (top, height) => top + (height ?? average));
  }

  final _floorsRead = <int>{};

  String _floorsKey(int start) => 'flow heights/$page/$start';

  static String _short(String view) =>
      view.substring(math.max(0, view.length - 8));

  Future<void> _readFloors(int start, List<BridgeView> views) async {
    if (!_floorsRead.add(start)) return;
    final String? kept;
    try {
      kept = await state.workspace.remembered(key: _floorsKey(start));
    } on Object {
      return;
    }
    final heights = {
      for (final one in (kept ?? '').split(' '))
        if (one.split(':') case [final view, final height, final width])
          if ((double.tryParse(height), double.tryParse(width)) case (
            final height?,
            final width?,
          ))
            view: Size(width, height),
    };
    for (final view in views) {
      if (heights[_short(view.id)] case final height?) {
        _floors.putIfAbsent(view.id, () => height);
        _floorsKept.putIfAbsent(view.id, () => height);
      }
    }
  }

  void measured(String view, Size size) {
    if (_floors[view] case final known?
        when known.width == size.width &&
            (known.height - size.height).abs() < 1) {
      return;
    }
    _floors[view] = size;
    _keepFloors?.cancel();
    _keepFloors = Timer(const Duration(seconds: 1), _keep);
  }

  void _keep() {
    if (_disposed) return;
    final starts = <int>{};
    for (final MapEntry(key: view, :value) in _floors.entries) {
      if (_floorsKept[view] == value) continue;
      _floorsKept[view] = value;
      if (indexOf(view) case final at?) starts.add(at - at % windowItems);
    }
    for (final start in starts) {
      final heights = [
        for (var at = start; at < start + windowItems; at++)
          if (peek(at) case final view?)
            if (floorOf(view.id) case Size(:final height, :final width))
              '${_short(view.id)}:${height.round()}:$width',
      ];
      state.workspace
          .remember(key: _floorsKey(start), value: heights.join(' '))
          .ignore();
    }
  }

  int? get count => _views.count;

  bool get arranged => _views.head ?? false;

  final arranging = ValueNotifier(false);

  final narrowPreview = ValueNotifier(false);

  final selected = ValueNotifier<String?>(null);
  void select(String view) => selected.value = view;

  final hovered = ValueNotifier<String?>(null);
  void hover(String view, bool over) {
    if (_disposed || !over && hovered.value != view) return;
    hovered.value = over ? view : null;
  }

  final tileTops = <String, double>{};

  int? rangePress;
  final blockRange = ValueNotifier<BlockRange?>(null);

  final _blockBoxes = <String, RenderBox>{};

  void placed(String view, RenderBox box) => _blockBoxes[view] = box;

  void unplaced(String view, RenderBox box) {
    if (_blockBoxes[view] == box) _blockBoxes.remove(view);
  }

  Iterable<String> get placedViews => arranged || arranging.value
      ? tileTops.keys.where((id) => _keys[id]?.currentState != null)
      : _blockBoxes.keys;

  String? blockAt(Offset global) {
    for (final MapEntry(key: view, value: box) in _blockBoxes.entries) {
      if (box.attached &&
          box.hasSize &&
          (box.localToGlobal(.zero) & box.size).contains(global)) {
        return view;
      }
    }
    return null;
  }

  ({String first, String last})? rangeEnds() {
    final range = blockRange.value;
    if (range == null) return null;
    final anchor = indexOf(range.anchor);
    final extent = indexOf(range.extent);
    if (anchor == null || extent == null) return null;
    return anchor <= extent
        ? (first: range.anchor, last: range.extent)
        : (first: range.extent, last: range.anchor);
  }

  bool inRange(String view) {
    final ends = rangeEnds();
    if (ends == null) return false;
    final at = indexOf(view);
    final first = indexOf(ends.first);
    final last = indexOf(ends.last);
    return at != null &&
        first != null &&
        last != null &&
        first <= at &&
        at <= last;
  }

  Future<void> deleteRange() async {
    final ends = rangeEnds();
    if (ends == null) return;
    final first = indexOf(ends.first)!;
    final last = indexOf(ends.last)!;
    final ids = [for (var i = first; i <= last; i++) ?peek(i)?.id];
    blockRange.value = null;
    if (ids.length != last - first + 1) {
      state.report('Select the Blocks again before deleting them.');
      return;
    }
    await write(
      mutation(
        .removeViews,
        page: page,
        view: ends.first,
        lastView: ends.last,
        views: ids,
      ),
      const [],
    );
  }

  Future<void> copyRange() async {
    final ends = rangeEnds();
    if (ends == null) return;
    final first = indexOf(ends.first)!;
    final last = indexOf(ends.last)!;
    final generation = _views.generation;
    final range = <BridgeView>[];
    for (var i = first; i <= last; i++) {
      final view = await viewAt(i);
      if (view == null ||
          generation != _views.generation ||
          rangeEnds() != ends) {
        state.report('Select the Blocks again before copying them.');
        return;
      }
      range.add(view);
    }
    if (range.any(
      (v) => switch (v.kind) {
        .section || .code || .math || .embed || .database => false,
        _ => true,
      },
    )) {
      await _copyBlocks(range, generation: generation);
    } else {
      await SectionMarkdown.copy(await _markdown(range));
    }
  }

  final recentApps = <VoidCallback>{};
  final tableQueries =
      <
        String,
        ({BridgeTab tab, String? search, DateTime month, VoidCallback export})
        Function()
      >{};
  final blockRows = <String, List<MenuEntry> Function()>{};

  String? _arrangeFrom;

  void arrange(String view) {
    selected.value = null;
    _arrangeFrom = view;
    startArranging();
  }

  void startArranging() => arranging.value = true;

  String? takeArrangeFrom() {
    final view = _arrangeFrom;
    _arrangeFrom = null;
    return view;
  }

  Future<void> moveBlock(String view, String? after) => write(
    mutation(.moveViews, page: page, view: view, lastView: view, after: after),
    const [],
  ).then((_) {}, onError: (Object _) {});

  Future<void> stepBlock(String view, int by) async {
    final index = indexOf(view);
    if (index == null) return;
    final edge = index + by;
    final next = await viewAt(edge);
    if (next == null) return;
    final after = by > 0 ? next : await viewAt(edge - 1);
    if (by < 0 && edge > 0 && after == null) return;
    await moveBlock(view, after?.id);
  }

  String? lastFocused;
  Future<PastePoint?>? pendingPaste;

  final caret = ValueNotifier<Caret?>(null);

  final pastedCopy = ValueNotifier<({String view, CopiedView copied})?>(null);

  final _boards = <String, (BoardController, int)>{};

  BoardController boardFor(BridgeView view) {
    final (board, users) = _boards[view.id] ?? (BoardController(this, view), 0);
    _boards[view.id] = (board, users + 1);
    return board;
  }

  void releaseBoard(BridgeView view) {
    if (_disposed) return;
    final held = _boards[view.id];
    if (held == null) return;
    final (board, users) = held;
    if (users > 1) {
      _boards[view.id] = (board, users - 1);
    } else {
      _boards.remove(view.id);
      final pages = board.pages;
      if (pages == null || pages.attachment == null) {
        board.dispose();
        return;
      }
      pages.pause();
      _boards[view.id] = (board, 0);
      var left = DrawnImages.kept;
      for (final (idle, count) in _boards.values.toList().reversed) {
        if (count == 0) left -= idle.pages!.keepPictures(left);
      }
    }
  }

  final fullBoard = ValueNotifier<BridgeView?>(null);

  final enterBlock = ValueNotifier<String?>(null);
  final focusBlock = ValueNotifier<String?>(null);

  final cellDrops = <String, CellDrop>{};

  final picks = PicksOnPage();

  final uploads = ValueNotifier<List<PendingUpload>>(const []);

  void addUpload(PendingUpload upload) {
    if (!_disposed) uploads.value = [...uploads.value, upload];
  }

  void removeUpload(PendingUpload upload) {
    if (!_disposed) {
      uploads.value = [
        for (final shown in uploads.value)
          if (shown != upload) shown,
      ];
    }
  }

  StreamSubscription<BridgeChange>? _followed;
  bool _disposed = false;

  final ready = ValueNotifier(true);
  late final outline = PageOutline(this);

  void start() {
    if (state.pageWork(page) case final work?) {
      ready.value = false;
      unawaited(
        work.whenComplete(() async {
          if (_disposed) return;
          await _views.reread();
          if (!_disposed) {
            ready.value = true;
            outline.refresh();
          }
        }),
      );
    }
    state.newDay.follow();
    _followed = follow(
      state.workspace,
      BridgeResource(kind: .views, page: page),
    ).listen((_) => unawaited(_views.reread()), onError: _report);
    outline.start();
  }

  BridgeView? peek(int index) => _views.peek(index);

  BridgeView? at(int index) => _views.at(index);

  int? indexOf(String view) => _views.indexWhere((shown) => shown.id == view);

  BridgeView? textFrom(int index, int by) {
    for (var at = index; ; at += by) {
      final view = _views.at(at);
      if (view == null || view.kind == .section) return view;
    }
  }

  BridgeView? caretFrom(int index, int by) {
    for (var at = index; ; at += by) {
      final view = _views.at(at);
      if (view == null || takesCaret(view)) return view;
    }
  }

  static bool takesCaret(BridgeView view) =>
      view.kind == .section || view.kind == .code || view.kind == .math;

  bool stepCaret(
    int index,
    int by, {
    bool below = false,
    VoidCallback? beforeMove,
  }) {
    if (!ready.value) return false;
    final neighbour = caretFrom(index + by, by);
    if (neighbour == null && !below) return false;
    beforeMove?.call();
    if (neighbour == null) {
      caretAfter(index);
      return true;
    }
    moveCaret(Caret(neighbour.id, by < 0 ? caretEnd : 0, kind: neighbour.kind));
    return true;
  }

  final _seek = ValueNotifier<Caret?>(null);

  ({int index, bool sectionFirst})? _after;

  bool get leaving => _after != null;

  var _adding = false;

  bool get adding => _adding;

  void seekTo(Caret caret, {int? window}) {
    if (_disposed) return;
    if (window != null) unawaited(viewAt(window));
    _seek.value = caret;
  }

  void clearPending() {
    find.cancelPlacement();
    _seek.value = null;
    _after = null;
    _reveal = null;
    caret.value = null;
    _step = null;
    enterBlock.value = null;
    focusBlock.value = null;
  }

  void _landSeek() {
    final caret = _seek.value;
    if (caret == null || indexOf(caret.view) == null) return;
    _seek.value = null;
    _publish(caret);
  }

  late final find = PageFind(this);
  Reveal? _reveal;

  void _offerReveal() {
    if (state.reveal.value case final reveal? when reveal.page == page) {
      state.reveal.value = null;
      if (reveal.find case final query?) {
        find.start(hit: query, block: reveal.block);
        return;
      }
      _reveal = reveal;
      _landReveal();
    }
  }

  void _landReveal() {
    final reveal = _reveal;
    final count = this.count;
    if (reveal == null || count == null) return;
    for (var at = 0; at < count; at++) {
      final view = _views.at(at);
      if (view == null) return;
      if (view.block == reveal.block) {
        _reveal = null;
        if (reveal.offset case final offset?) {
          seekTo(Caret(view.id, offset));
        } else {
          selected.value = view.id;
        }
        return;
      }
    }
    _reveal = null;
  }

  void _viewsChanged() {
    outline.discover();
    _step?.call();
    _landSeek();
    _landAfter();
    _landReveal();
    notifyListeners();
  }

  ({bool loading, BridgeView? view}) _firstBelow(
    int index,
    bool Function(BridgeView) takes,
  ) {
    final count = this.count;
    if (count == null) return (loading: true, view: null);
    for (var at = index + 1; at < count; at++) {
      final view = _views.at(at);
      if (view == null) return (loading: true, view: null);
      if (takes(view)) return (loading: false, view: view);
    }
    return (loading: false, view: null);
  }

  void caretAfter(int index, {bool sectionFirst = false}) {
    _after = (index: index, sectionFirst: sectionFirst);
    _landAfter();
  }

  void _landAfter() {
    final after = _after;
    if (after == null) return;
    if (!ready.value) {
      _after = null;
      return;
    }
    if (after.sectionFirst) {
      final section = _firstBelow(after.index, (view) => view.kind == .section);
      if (section.loading) return;
      if (section.view case final view?) {
        _after = null;
        seekTo(Caret(view.id, 0, kind: view.kind));
        return;
      }
    }
    final next = _firstBelow(after.index, takesCaret);
    if (next.loading) return;
    if (next.view case final view?) {
      _after = null;
      seekTo(Caret(view.id, 0, kind: view.kind));
      return;
    }
    final count = this.count;
    if (count == null) return;
    final last = _views.at(count - 1);
    if (last == null) return;
    _after = null;
    if (last.kind != .section) {
      final id = newId();
      seekTo(Caret(id, 0));
      _adding = true;
      write(
        mutation(.addSection, page: page, after: last.id, id: id, text: ''),
        const [],
      ).whenComplete(() => _adding = false).then((_) => viewAt(count)).ignore();
      return;
    }
    if (keyFor(last.id).currentState case final ParagraphTail section
        when section.tailParagraph()) {
      return;
    }
    seekTo(Caret(last.id, caretEnd));
    _tail(last.block).ignore();
  }

  Future<void> _tail(String block) async {
    await settle(block);
    final paragraphs = (await state.read(
      query(.section, page: page, block: block),
    )).section;
    final edits = <BridgeSectionEdit>[];
    SectionModel(paragraphs, send: edits.addAll).tail();
    if (edits.isNotEmpty) {
      await write(
        mutation(.editSection, page: page, block: block, edits: edits),
        [block],
      );
    }
  }

  final _sectionWrites = <String, List<Future<void>>>{};

  void trackWrites(String block, Future<void> drained) {
    final shown = _sectionWrites[block] ??= [];
    shown.add(drained);
    unawaited(
      drained.whenComplete(() {
        shown.remove(drained);
        if (shown.isEmpty) _sectionWrites.remove(block);
      }),
    );
  }

  Future<void> settle(String block) async {
    var writes = _sectionWrites[block];
    while (writes != null) {
      await Future.wait(writes);
      writes = _sectionWrites[block];
    }
  }

  final _pending = <String, int>{};
  final _sent = <String, int>{};
  final _settled = StreamController<String>.broadcast();
  final _refused = StreamController<String>.broadcast(sync: true);
  final _written = StreamController<void>.broadcast();

  int pending(String block) => _pending[block] ?? 0;
  int sent(String block) => _sent[block] ?? 0;

  Stream<String> get settled => _settled.stream;

  Stream<String> get refused => _refused.stream;

  Stream<void> get written => _written.stream;

  void reread(String block) {
    if (!_disposed) _settled.add(block);
  }

  Future<void> removeBlock(BridgeView view) => write(
    mutation(.removeView, page: page, view: view.id),
    [view.block],
  ).then((_) {}, onError: (Object _) {});

  Future<void> duplicateBlock(BridgeView view) => write(
    mutation(
      .copyBlock,
      page: page,
      after: view.id,
      source: page,
      view: view.id,
    ),
    const [],
  ).then((_) {}, onError: (Object _) {});

  Future<(String, String)> _markdown(List<BridgeView> views) => state.workspace
      .markdownOfViews(page: page, first: views.first.id, last: views.last.id);

  Future<void> copyBlock(BridgeView view) => _copyBlocks([view]);

  Future<void> _copyBlocks(List<BridgeView> views, {int? generation}) async {
    state.copiedView = null;
    state.copiedBlock = null;
    Future<List<BridgeAnswer>> read() async => [
      for (final view in views)
        await state.read(
          query(.blockMarkdown, page: page, block: view.block, view: view.id),
        ),
    ];
    try {
      var answers = await read();
      var text = answers.first.text;
      if (generation != null) {
        for (var attempt = 0; ; attempt++) {
          text = (await _markdown(views)).$1;
          final checked = await read();
          final stable = views.asMap().keys.every(
            (i) =>
                answers[i].drawnFrom.single.seq ==
                checked[i].drawnFrom.single.seq,
          );
          if (_disposed ||
              generation != _views.generation ||
              rangeEnds() != (first: views.first.id, last: views.last.id) ||
              !stable && attempt == 1) {
            state.report('Select the Blocks again before copying them.');
            return;
          }
          if (stable) break;
          answers = checked;
        }
      }
      final blocks = <BlockSource>[];
      final omitted = <String>[];
      for (final (i, view) in views.indexed) {
        final answer = answers[i];
        final name = switch (view.kind) {
          .media => answer.text ?? 'File',
          .whiteboard => view.title.isEmpty ? 'Whiteboard' : view.title,
          .database => view.title.isEmpty ? 'Table' : view.title,
          _ => view.title.isEmpty ? view.kind.name : view.title,
        };
        if (views.length > 1 && view.kind == .database && view.tables.isEmpty) {
          omitted.add(name);
          continue;
        }
        blocks.add((
          view: view.id,
          version: answer.drawnFrom.single.seq + 1,
          name: name,
        ));
      }
      final copy = await writePageCopy(text ?? '');
      if (copy != null) {
        state.copiedBlock = (copy: copy, page: page, blocks: blocks);
      } else {
        omitted.addAll(blocks.map((b) => b.name));
      }
      if (omitted.isNotEmpty) {
        state.report(
          'Liquid could not copy these Blocks: ${omitted.join(', ')}.',
        );
      }
    } on Object catch (error) {
      state.report('Liquid could not copy the selection: $error');
    }
  }

  Future<bool> pasteBlock(CopiedBlock copied, String? after) async {
    final missed = <String>[];
    for (final block in copied.blocks) {
      try {
        final added = await write(
          mutation(
            .copyBlock,
            page: page,
            after: after,
            source: copied.page,
            view: block.view,
            version: block.version,
          ),
          const [],
          shouldReport: unreported,
        );
        after = added.view!;
      } on Object {
        missed.add(block.name);
      }
    }
    if (missed.isNotEmpty &&
        (copied.blocks.length > 1 || copied.copy.text.isEmpty)) {
      state.report('Liquid could not paste ${missed.join(', ')}.');
    }
    return missed.length < copied.blocks.length;
  }

  Future<bool> pasteCopy(CopiedView copied, String? after) async {
    try {
      final added = await write(
        mutation(
          .duplicateTable,
          page: page,
          after: after,
          block: copied.table,
          text: '${copied.copy.text} copy',
          tabs: copied.tabs,
        ),
        const [],
      );
      pastedCopy.value = (view: added.view!, copied: copied);
      return true;
    } on Object {
      return false;
    }
  }

  Future<void> Function() writing(BridgeMutation change, List<String> blocks) =>
      () => write(change, blocks, inTurn: true, shouldReport: unreported);

  Future<BridgeApplied> write(
    BridgeMutation change,
    List<String> blocks, {
    SeenChanges? shownIn,
    bool inTurn = false,
    bool retryText = false,
    bool Function(Object error)? shouldReport,
  }) async {
    for (final block in blocks) {
      _pending[block] = pending(block) + 1;
      _sent[block] = sent(block) + 1;
    }
    try {
      final applied = await state.apply(
        change,
        inTurn: inTurn,
        retryText: retryText,
        shouldReport: shouldReport,
      );
      shownIn?.wrote(applied);
      return applied;
    } on Object {
      if (!_disposed) blocks.forEach(_refused.add);
      rethrow;
    } finally {
      for (final block in blocks) {
        final left = _pending[block] = pending(block) - 1;
        if (left == 0 && !_disposed) _settled.add(block);
      }
      if (!_disposed) _written.add(null);
    }
  }

  final _keys = <String, GlobalKey>{};

  GlobalKey keyFor(String view) =>
      _keys.putIfAbsent(view, () => GlobalKey(debugLabel: view));

  Rect? caretRectOf(String view) => switch (keyFor(view).currentState) {
    final CaretRect block => block.caretRect(),
    _ => null,
  };

  void adoptKey(String view, GlobalKey key) => _keys[view] = key;

  Future<int> sectionLength(String block) async {
    final answer = await state.read(query(.section, page: page, block: block));
    var length = -1;
    for (final paragraph in answer.section) {
      length += 1;
      for (final run in paragraph.runs) {
        length += run.text.length;
      }
    }
    return length;
  }

  Future<void> turnIntoSection(BridgeView view, int index) async {
    final above = index > 0 ? peek(index - 1) : null;
    final joins =
        above != null && above.kind == .section && above.tile == view.tile
        ? above
        : null;
    final offset = joins == null ? 0 : await sectionLength(joins.block) + 1;
    await write(mutation(.turnIntoText, page: page, block: view.block), [
      view.block,
    ]);
    seekTo(Caret((joins ?? view).id, offset));
  }

  bool get closed => _disposed;

  void moveCaret(Caret caret) {
    clearPending();
    _publish(caret);
  }

  int _caretSerial = 0;

  int get caretSerial => _caretSerial;

  void _publish(Caret caret) {
    _caretSerial++;
    if (!_disposed) this.caret.value = caret;
  }

  Future<BridgeView?> viewAt(int index) => _views.load(index);

  void _report(Object error) {
    if (!_disposed) state.readFailed(error);
  }

  @override
  void dispose() {
    _keepFloors?.cancel();
    _keep();
    _disposed = true;
    if (_followed case final followed?) {
      state.newDay.leave();
      unawaited(followed.cancel());
    }
    find.dispose();
    outline.dispose();
    _views.dispose();
    caret.dispose();
    _seek.dispose();
    state.reveal.removeListener(_offerReveal);
    pastedCopy.dispose();
    arranging.dispose();
    blockRange.dispose();
    hovered.dispose();
    narrowPreview.dispose();
    selected.dispose();
    uploads.dispose();
    for (final (board, _) in _boards.values) {
      board.dispose();
    }
    fullBoard.dispose();
    enterBlock.dispose();
    focusBlock.dispose();
    ready.dispose();
    unawaited(_settled.close());
    unawaited(_refused.close());
    unawaited(_written.close());
    super.dispose();
  }
}

abstract interface class CellDrop() {
  bool hover(Offset global);
  void leave();
  Future<void> drop(List<MediaSource> sources, Offset global);
}
