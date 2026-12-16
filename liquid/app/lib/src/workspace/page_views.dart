import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../rust/api/section.dart' show BridgeSectionEdit;
import '../rust/api/workspace.dart';
import '../whiteboard/board_controller.dart';
import '../menu.dart';
import 'follow.dart';
import 'section/section_model.dart' show SectionModel;
import 'media_block.dart';
import 'paste.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

const caretEnd = 1 << 30;

typedef BlockRange = ({String anchor, String extent});

@immutable
class Caret {
  const Caret(
    this.view,
    this.offset, {
    this.kind = BridgeBlockKind.section,
    this.request,
  });

  final String view;

  final BridgeBlockKind kind;

  final int offset;

  final Object? request;

  Caret _of(Object request) =>
      Caret(view, offset, kind: kind, request: request);
}

abstract interface class ParagraphTail {
  Future<void> tailParagraph(Object request);
}

abstract interface class CaretRect {
  Rect? caretRect();
}

Rect? editableCaretRect(GlobalKey field, TextEditingController text) {
  if (_laidOutEditable(field) case final editable?) {
    final local = _localCaret(editable, text);
    return Rect.fromPoints(
      editable.localToGlobal(local.topLeft),
      editable.localToGlobal(local.bottomRight),
    );
  }
  return null;
}

void revealEditableCaret(GlobalKey field, TextEditingController text) {
  if (_laidOutEditable(field) case final editable?) {
    editable.showOnScreen(rect: _localCaret(editable, text));
  }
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

class PageViews extends ChangeNotifier {
  PageViews(this.state, this.page) {
    _views.addListener(_viewsChanged);
  }

  final WorkspaceState state;
  final String page;

  late final _views = WindowedList<BridgeView, bool>(
    (start, limit) async {
      final answer = await state.read(
        query(BridgeQueryKind.views, page: page, start: start, limit: limit),
      );
      if (!answer.arranged) await _readFloors(answer.views);
      return (answer.count, answer.arranged, answer.views);
    },
    _report,
    kept: keptViewWindows,
  );

  final _floors = <String, double>{};
  final _floorsKept = <String, double>{};
  Timer? _keepFloors;

  double? floorOf(String view) => _floors[view];

  double? measuredTop(int index) {
    final heights = <double?>[
      for (var at = 0; at < index; at++)
        switch (peek(at)) {
          final view? => floorOf(view.id),
          null => null,
        },
    ];
    final known = heights.whereType<double>();
    if (known.isEmpty) return null;
    final average = known.reduce((sum, height) => sum + height) / known.length;
    return heights.fold<double>(0, (top, height) => top + (height ?? average));
  }

  Future<void> _readFloors(List<BridgeView> views) async {
    for (final view in views) {
      if (_floors.containsKey(view.id)) continue;
      try {
        final kept = double.tryParse(
          await state.workspace.remembered(key: 'flow height/${view.id}') ?? '',
        );
        if (kept == null) continue;
        _floors.putIfAbsent(view.id, () => kept);
        _floorsKept.putIfAbsent(view.id, () => kept);
      } on Object {
        return;
      }
    }
  }

  void measured(String view, double height) {
    if ((_floors[view] ?? -1) - height case final diff when diff.abs() < 1) {
      return;
    }
    _floors[view] = height;
    _keepFloors?.cancel();
    _keepFloors = Timer(const Duration(seconds: 1), _keep);
  }

  void _keep() {
    if (_disposed) return;
    for (final MapEntry(key: view, :value) in _floors.entries) {
      if (_floorsKept[view] == value) continue;
      _floorsKept[view] = value;
      unawaited(
        state.workspace
            .remember(key: 'flow height/$view', value: value.round().toString())
            .then((_) {}, onError: (Object _) {}),
      );
    }
  }

  int? get count => _views.count;

  bool get arranged => _views.head ?? false;

  final arranging = ValueNotifier(false);

  final narrowPreview = ValueNotifier(false);

  final selected = ValueNotifier<String?>(null);
  Object? selectRequest;

  void select(String view, Object request) {
    selectRequest = request;
    selected.value = view;
  }

  final tileTops = <String, double>{};

  final blockRange = ValueNotifier<BlockRange?>(null);

  final _blockBoxes = <String, RenderBox>{};

  void placed(String view, RenderBox box) => _blockBoxes[view] = box;

  void unplaced(String view, RenderBox box) {
    if (_blockBoxes[view] == box) _blockBoxes.remove(view);
  }

  String? blockAt(Offset global) {
    for (final MapEntry(key: view, value: box) in _blockBoxes.entries) {
      if (box.attached &&
          box.hasSize &&
          (box.localToGlobal(Offset.zero) & box.size).contains(global)) {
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

  final blockRows = <String, List<MenuEntry> Function()>{};

  String? _arrangeFrom;

  void arrange(String view) {
    selected.value = null;
    _arrangeFrom = view;
    startArranging();
  }

  Object? arrangeRequest;

  void startArranging() {
    arrangeRequest = beginRequest();
    arranging.value = true;
  }

  String? takeArrangeFrom() {
    final view = _arrangeFrom;
    _arrangeFrom = null;
    return view;
  }

  Future<void> moveBlock(String view, String? after) => write(
    mutation(
      BridgeMutationKind.moveViews,
      page: page,
      view: view,
      lastView: view,
      after: after,
    ),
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

  final caret = ValueNotifier<Caret?>(null);

  final pastedCopy = ValueNotifier<({String view, CopiedView copied})?>(null);

  final _boards = <String, (BoardController, int)>{};

  BoardController boardFor(BridgeView view) {
    final (board, users) = _boards[view.id] ?? (BoardController(this, view), 0);
    _boards[view.id] = (board, users + 1);
    return board;
  }

  void releaseBoard(BridgeView view) {
    final held = _boards[view.id];
    if (held == null) return;
    final (board, users) = held;
    if (users > 1) {
      _boards[view.id] = (board, users - 1);
    } else {
      _boards.remove(view.id);
      board.dispose();
    }
  }

  final fullBoard = ValueNotifier<({BridgeView view, Object request})?>(null);

  final focusBoard = ValueNotifier<({String? view, Object request})?>(null);

  final cellDrops = <String, CellDrop>{};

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

  void start() {
    if (state.pageWork(page) case final work?) {
      ready.value = false;
      unawaited(
        work.whenComplete(() async {
          if (_disposed) return;
          await _views.reread();
          if (!_disposed) ready.value = true;
        }),
      );
    }
    _followed = follow(
      state.workspace,
      BridgeResource(kind: BridgeResourceKind.views, page: page),
    ).listen((_) => unawaited(_views.reread()), onError: _report);
  }

  BridgeView? peek(int index) => _views.peek(index);

  BridgeView? at(int index) => _views.at(index);

  int? indexOf(String view) => _views.indexWhere((shown) => shown.id == view);

  BridgeView? textFrom(int index, int by) {
    for (var at = index; ; at += by) {
      final view = _views.at(at);
      if (view == null || view.kind == BridgeBlockKind.section) return view;
    }
  }

  BridgeView? caretFrom(int index, int by) {
    for (var at = index; ; at += by) {
      final view = _views.at(at);
      if (view == null || _takesCaret(view)) return view;
    }
  }

  static bool _takesCaret(BridgeView view) =>
      view.kind == BridgeBlockKind.section ||
      view.kind == BridgeBlockKind.code ||
      view.kind == BridgeBlockKind.math;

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
      unawaited(caretAfter(index));
      return true;
    }
    moveCaret(Caret(neighbour.id, by < 0 ? caretEnd : 0, kind: neighbour.kind));
    return true;
  }

  Caret? _seek;

  Object beginRequest() => state.beginNavigation();

  bool isCurrent(Object request) =>
      !_disposed && state.navigationIsCurrent(request);

  Future<void> _navigate(Future<void> Function(Object request) step) async {
    try {
      await step(beginRequest());
    } on Object catch (_) {}
  }

  Future<void> land(Object request, Caret caret, {int? window}) async {
    if (window != null) await viewAt(window);
    _seekTo(request, caret);
  }

  void _seekTo(Object request, Caret caret) {
    if (!isCurrent(request)) return;
    _seek = caret._of(request);
    _landSeek();
  }

  void _landSeek() {
    final caret = _seek;
    if (caret == null || indexOf(caret.view) == null) return;
    _seek = null;
    if (caret.request case final request? when isCurrent(request)) {
      _publish(caret);
    }
  }

  void _viewsChanged() {
    _landSeek();
    notifyListeners();
  }

  Future<bool> _caretToFirst(
    int index,
    bool Function(BridgeView) takes,
    Object request,
  ) async {
    final count = this.count ?? 0;
    for (var at = index + 1; at < count; at++) {
      final view = await viewAt(at);
      if (view == null || !isCurrent(request)) return true;
      if (takes(view)) {
        _seekTo(request, Caret(view.id, 0, kind: view.kind));
        return true;
      }
    }
    return false;
  }

  Future<void> caretAfter(int index, {bool sectionFirst = false}) =>
      _navigate((request) async {
        if (!ready.value) return;
        final count = this.count ?? 0;
        if (sectionFirst &&
            await _caretToFirst(
              index,
              (view) => view.kind == BridgeBlockKind.section,
              request,
            )) {
          return;
        }
        if (await _caretToFirst(index, _takesCaret, request)) return;
        final last = await viewAt(count - 1);
        if (last == null || !isCurrent(request)) return;
        if (last.kind != BridgeBlockKind.section) {
          final added = await write(
            mutation(
              BridgeMutationKind.addSection,
              page: page,
              after: last.id,
              text: '',
            ),
            const [],
          );
          await viewAt(count);
          _seekTo(request, Caret(added.view!, 0));
          return;
        }
        if (keyFor(last.id).currentState case final ParagraphTail section) {
          await section.tailParagraph(request);
          return;
        }
        await settle(last.block);
        if (!isCurrent(request)) return;
        await tailParagraph(last.block, last.id, request);
      });

  Future<void> tailParagraph(String block, String view, Object request) async {
    final paragraphs = (await state.read(
      query(BridgeQueryKind.section, page: page, block: block),
    )).section;
    if (!isCurrent(request)) return;
    final edits = <BridgeSectionEdit>[];
    SectionModel(paragraphs, send: edits.addAll).tail();
    if (edits.isNotEmpty) {
      await write(
        mutation(
          BridgeMutationKind.editSection,
          page: page,
          block: block,
          edits: edits,
        ),
        [block],
      );
    }
    _seekTo(request, Caret(view, caretEnd));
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

  int pending(String block) => _pending[block] ?? 0;
  int sent(String block) => _sent[block] ?? 0;

  Stream<String> get settled => _settled.stream;

  void reread(String block) {
    if (!_disposed) _settled.add(block);
  }

  Future<void> duplicateBlock(BridgeView view) => write(
    mutation(
      BridgeMutationKind.copyBlock,
      page: page,
      after: view.id,
      source: page,
      view: view.id,
    ),
    const [],
  ).then((_) {}, onError: (Object _) {});

  Future<void> copyBlock(BridgeView view) async {
    state.copiedView = null;
    try {
      final answer = await state.read(
        query(BridgeQueryKind.blockMarkdown, page: page, block: view.block),
      );
      final text = answer.text ?? '';
      await writeClipboard(text);
      final written = await readClipboard();
      state.copiedBlock = (
        text: text,
        change: written.change,
        page: page,
        view: view.id,
      );
    } on Object catch (error) {
      state.report('Liquid could not copy the Block: $error');
    }
  }

  Future<bool> pasteBlock(CopiedBlock copied, String? after) async {
    try {
      await write(
        mutation(
          BridgeMutationKind.copyBlock,
          page: page,
          after: after,
          source: copied.page,
          view: copied.view,
        ),
        const [],
      );
      return true;
    } on Object {
      return false;
    }
  }

  Future<bool> pasteCopy(CopiedView copied, String? after) async {
    try {
      final added = await write(
        mutation(
          BridgeMutationKind.duplicateTable,
          page: page,
          after: after,
          block: copied.table,
          text: '${copied.text} copy',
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

  Future<BridgeApplied> write(
    BridgeMutation change,
    List<String> blocks, {
    EditChain? chain,
  }) async {
    for (final block in blocks) {
      _pending[block] = pending(block) + 1;
      _sent[block] = sent(block) + 1;
    }
    try {
      return await state.apply(change, chain: chain);
    } finally {
      for (final block in blocks) {
        final left = _pending[block] = pending(block) - 1;
        if (left == 0 && !_disposed) _settled.add(block);
      }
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
    final answer = await state.read(
      query(BridgeQueryKind.section, page: page, block: block),
    );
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
    final request = beginRequest();
    final above = index > 0 ? peek(index - 1) : null;
    final offset = above != null && above.kind == BridgeBlockKind.section
        ? await sectionLength(above.block) + 1
        : 0;
    if (!isCurrent(request)) return;
    final applied = await write(
      mutation(BridgeMutationKind.turnIntoText, page: page, block: view.block),
      [view.block],
    );
    await land(request, Caret(applied.view ?? view.id, offset));
  }

  bool get closed => _disposed;

  void moveCaret(Caret caret) => _publish(caret._of(beginRequest()));

  void _publish(Caret caret) {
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
    unawaited(_followed?.cancel());
    _views.dispose();
    caret.dispose();
    pastedCopy.dispose();
    arranging.dispose();
    blockRange.dispose();
    narrowPreview.dispose();
    selected.dispose();
    uploads.dispose();
    for (final (board, _) in _boards.values) {
      board.dispose();
    }
    fullBoard.dispose();
    focusBoard.dispose();
    ready.dispose();
    unawaited(_settled.close());
    super.dispose();
  }
}

abstract interface class CellDrop {
  bool hover(Offset global);
  void leave();
  Future<void> drop(List<MediaSource> sources, Offset global);
}
