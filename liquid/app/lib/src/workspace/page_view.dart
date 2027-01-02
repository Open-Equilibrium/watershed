import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../agent/file_find.dart';
import '../shortcuts/keymap.dart';
import 'page_find.dart';
import '../pasted_keys/name_text.dart';
import '../controls.dart';
import '../editing/spell_checker.dart';
import '../spelling/spelling.dart';
import '../spelling/spelling_menu.dart';
import '../drop_hint.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/history.dart' show BridgeObjectChange;
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../session/session_state.dart' show SessionState;
import 'roles.dart' show pageProtected, setProtection;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../under_key.dart';
import 'web/web_embed_view.dart';
import 'calculation_block.dart';
import 'chart_block.dart';
import 'comments.dart';
import 'code_block.dart';
import 'import_files.dart';
import 'markdown_export.dart';
import 'math_block.dart';
import 'explorer.dart';
import 'lookup.dart';
import 'pending_values.dart';
import 'page_delete.dart';
import 'row_delete.dart';
import 'row_menu.dart' show HoverRegion, moveToRow;
import 'media_block.dart';
import 'agent_review.dart';
import 'arrange_bar.dart';
import 'arrange_layout.dart' show arrangedWidth;
import 'app_block.dart';
import 'arranged_page.dart';
import '../diff/change_look.dart';
import '../format.dart' show counted;
import 'block_handle.dart';
import 'conversation_reference.dart';
import 'page_views.dart';
import 'start_choices.dart';
import 'stored_name.dart';
import 'table_block.dart';
import 'section_block.dart';
import 'section/section_spelling.dart';
import '../agent/session_menus.dart' show menuEntries;
import 'section/outline_view.dart';
import 'section/page_outline.dart';
import 'wheel_latch.dart';
import 'whiteboard_block.dart';
import 'move_rows.dart';
import 'page_edited.dart';
import 'page_icon.dart';
import 'paste.dart' show writeClipboard;
import 'section/section_links.dart' show pageLink;
import 'template_lines.dart';
import 'value_change.dart';
import 'workspace_state.dart';

typedef RowOnPage = ({
  int version,
  Future<void> Function(int version, String title)? rename,
  bool written,
  String? title,
  Widget Function(BuildContext context, Widget title) titled,
  String? Function() unread,
  bool Function() discard,
  Widget Function(BuildContext context, VoidCallback intoText) fields,
  Widget? Function(BuildContext context, PageViews views) start,
});

class const WorkspacePage({
  super.key,
  required final WorkspaceState state,
  required final OpenPage open,
  final bool version = false,
  final ({String title, String icon})? deleted,
  final Widget? below,
  final bool closed = false,
  final List<BridgeObjectChange> marks = const [],
  final List<HostAgent> agents = const [],
  final SessionState? sessions,
  final Widget Function(Widget comments)? header,
  final Widget? meta,
  final Future<void> Function(String title)? rename,
  final Widget Function(PageViews views, BridgeView view)? conversation,
  final RowOnPage? row,
}) extends StatefulWidget {
  @override
  State<WorkspacePage> createState() => _WorkspacePageState();
}

class _WorkspacePageState() extends State<WorkspacePage> with Owns {
  late final VoidCallback _finished;
  int get _titleVersion =>
      widget.row?.version ??
      widget.state.pendingValues.version(_tree.value.byId(widget.open.page));

  late final _title = StoredName(
    _stored,
    view: widget.open.page,
    place: draftAt(widget.open.page),
    live: widget.row == null,
    state: widget.row == null && widget.rename == null ? widget.state : null,
    version: () => _titleVersion,
    rename: (version, title) =>
        widget.row?.rename?.call(version, title) ??
        widget.rename?.call(title) ??
        widget.state.rename(widget.open.page, title, version: version),
    restore: () async {
      if (!mounted) return null;
      try {
        await widget.state.readPages(widget.open.area);
      } on Object catch (_) {}
      return mounted && _known != null ? (_known!, _titleVersion) : null;
    },
    quitting: () => widget.state.quitting,
    replaced: () {
      if (mounted) setState(() {});
    },
  );
  late final _titleFocus = own(
    FocusNode(
      debugLabel: 'Page title',
      onKeyEvent: (_, event) => _titleKey(event),
    ),
  );
  late final _views = PageViews(widget.state, widget.open.page)..start();
  late final _review = widget.version
      ? null
      : (PageReview(widget.state, widget.open.page, widget.agents)
          ..addListener(() => _reveal()));
  late final _comments = widget.version && !widget.closed
      ? null
      : PageComments(widget.state, widget.open.page, closed: widget.closed);
  String? _revealed;

  late final _scroll = own(ScrollController());
  static bool get _plain {
    final keys = HardwareKeyboard.instance;
    return !keys.isShiftPressed &&
        !keys.isMetaPressed &&
        !keys.isControlPressed &&
        !keys.isAltPressed;
  }

  final _choices = GlobalKey<StartChoicesState>(debugLabel: 'Start choices');
  var _inFirstLine = false;
  var _penned = false;
  var _dropping = false;

  bool get _unsaved => widget.state.unsaved.holds(widget.open.page);

  bool get _blank =>
      !widget.version &&
      widget.header == null &&
      widget.meta == null &&
      widget.row == null &&
      _views.count == 0 &&
      _title.controller.text.isEmpty &&
      _views.uploads.value.isEmpty &&
      !_views.arranging.value;

  String? get _parent => _unsaved
      ? widget.state.unsaved.placeOf(widget.open.page)!.parent
      : _tree.value.byId(widget.open.page)?.parent;

  var _firstLine = GlobalKey<SectionBlockState>(debugLabel: 'first-line');
  var _firstAdopted = false;

  ValueListenable<List<BridgePage>> get _tree =>
      widget.state.pages(widget.open.area);

  String? get _known =>
      _tree.value.byId(widget.open.page)?.title ??
      widget.row?.unread() ??
      widget.state.rowPages[widget.open.page]?.title;

  String get _stored => _known ?? widget.deleted?.title ?? '';

  @override
  void initState() {
    super.initState();
    listen(_tree, _titleChanged);
    widget.state.rowPages.addListener(_titleChanged);
    if (widget.row != null) {
      listen(widget.state.pendingValues, _titleChanged);
      _titleFocus.addListener(() {
        if (!_titleFocus.hasFocus) _title.write();
      });
    }
    listen(_views.enterBlock, () {
      final view = _views.enterBlock.value;
      if (view != null && _views.keyFor(view).currentContext == null) {
        unawaited(_scrollTo(view, () => _views.enterBlock.value == view));
      }
    });
    _views.ready.addListener(_readied);
    listen(_views.caret, _seek);
    listen(_views.find, _found);
    _views.addListener(() => _reveal(load: false));
    _views.addListener(_enterText);
    _views.addListener(_showComment);
    _views.comments = _comments;
    _comments?.onQuote = (view, mark) =>
        _views.seekTo(Caret(view, 0, mention: mark));
    _comments?.onEnter = () =>
        afterBuild(() => unawaited(_showWriting(_comments)));
    _comments?.addListener(_showComment);
    widget.state.commentReveal.addListener(_showComment);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.state.currentPage.value = _views;
    });
    _finished = widget.state.finishing.add(_title.typed);
    if (widget.open.fresh) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        widget.row != null ? _enterText() : _enterTitle();
      });
    }
    if (widget.row == null) _views.enterTitle = _enterTitle;
  }

  void _enterTitle() {
    _titleFocus.requestFocus();
    final title = _title.controller;
    title.selection = TextSelection(
      baseOffset: 0,
      extentOffset: title.text.length,
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!Visibility.of(context)) widget.state.webEmbeds.leave(widget.open.page);
  }

  @override
  void dispose() {
    widget.state.webEmbeds.leave(widget.open.page);
    if (widget.state.currentPage.value == _views) {
      widget.state.currentPage.value = null;
    }
    _finished();
    widget.state.rowPages.removeListener(_titleChanged);
    _title.dispose();
    _review?.dispose();
    widget.state.commentReveal.removeListener(_showComment);
    _comments?.dispose();
    _views.dispose();
    super.dispose();
  }

  final _blocks = GlobalKey();

  void _closeFind() {
    final origin = _views.find.origin;
    final context = origin?.context;
    if (context == null || !context.mounted) return _views.find.close();
    final view = context
        .findAncestorWidgetOfExactType<MediaDropZone>()
        ?.view
        .id;
    final index = view == null
        ? null
        : _views.indexOf(view) ?? _views.find.indexOf(view);
    _views.find.close();
    if (view != null && index == null) return;
    origin!.requestFocus();
    if (view == null) {
      unawaited(Scrollable.ensureVisible(context));
      return;
    }
    bool live() => mounted && origin.hasFocus;
    if (_blocks.currentContext?.findRenderObject() case final _BlockList list) {
      list.seek(index!, live);
    }
    afterBuild(() {
      if (!live() || !context.mounted) return;
      if (_views.caretRectOf(view) == null) {
        unawaited(Scrollable.ensureVisible(context, alignment: 0.3));
      } else {
        unawaited(_settleCaret(view, live));
      }
    });
  }

  void _found() {
    final find = _views.find;
    if (!find.placing) return;
    if (find.place case final place?) unawaited(_showFound(place, find.match));
  }

  Future<void> _showFound(FindPlace place, FileMatch? match) async {
    bool live() =>
        mounted &&
        _views.find.placing &&
        _views.find.match == match &&
        _views.find.place == place;
    if (place.index < 0) {
      if (_scroll.hasClients) _scroll.jumpTo(0);
      return;
    }
    if (_views.indexOf(place.view) == null) await _views.viewAt(place.index);
    if (!live()) return;
    if (_blocks.currentContext?.findRenderObject() case final _BlockList list) {
      list.seek(place.index, live);
    }
    if (match == null || place.title) {
      await _settleCaret(place.view, live, top: true);
    } else {
      final shown = await _scrollTo(place.view, live);
      await WidgetsBinding.instance.endOfFrame;
      if (shown != null && !shown.mounted) await _scrollTo(place.view, live);
    }
  }

  Future<void> _seek() async {
    final caret = _views.caret.value;
    if (caret == null) return;
    _views.outline.seeking(caret.heading);
    final serial = _views.caretSerial;
    bool live() => mounted && serial == _views.caretSerial;
    final settled = await _settleCaret(caret.view, live);
    if (mounted && serial == _views.caretSerial) {
      _views.outline.land(
        settled && _scroll.hasClients ? _scroll.offset : null,
      );
    }
  }

  Future<bool> _settleCaret(
    String view,
    bool Function() live, {
    bool top = false,
  }) async {
    final target = top ? null : view;
    var settled = 0;
    for (var tries = 0; tries < 100 && settled < 3; tries++) {
      final shown = await _scrollTo(view, live);
      if (shown == null || !shown.mounted || !live()) break;
      if (!_inView(shown, target)) _showCaret(shown, target);
      await WidgetsBinding.instance.endOfFrame;
      if (!live()) break;
      settled = shown.mounted && _inView(shown, target) ? settled + 1 : 0;
    }
    return settled == 3;
  }

  Future<BuildContext?> _scrollTo(String view, [bool Function()? live]) async {
    for (var tries = 0; tries < 50; tries++) {
      final count = _views.count ?? 0;
      if (!mounted ||
          !_scroll.hasClients ||
          count == 0 ||
          (live != null && !live())) {
        return null;
      }
      if (_views.keyFor(view).currentContext case final shown?
          when shown.mounted && _laidOut(shown)) {
        return shown;
      }
      final index = _views.indexOf(view);
      if (index == null) return null;
      _scroll.jumpTo(_offsetOf(view, index, count));
      await WidgetsBinding.instance.endOfFrame;
    }
    return null;
  }

  bool _laidOut(BuildContext context) => switch (context.findRenderObject()) {
    RenderBox box when box.attached && box.hasSize =>
      box.localToGlobal(.zero).isFinite,
    _ => false,
  };

  bool _inView(BuildContext context, String? view) {
    final box = context.findRenderObject();
    final scroll = RenderAbstractViewport.maybeOf(box) as RenderBox?;
    if (box is! RenderBox || scroll == null) return false;
    if (!box.attached || !box.hasSize || !scroll.attached || !scroll.hasSize) {
      return false;
    }
    final shown = _shownRect(box, view);
    final bounds = scroll.localToGlobal(.zero) & scroll.size;
    return shown.top >= bounds.top && shown.bottom <= bounds.bottom;
  }

  Rect _shownRect(RenderBox box, String? view) => view == null
      ? box.localToGlobal(.zero) & const Size(1, 1)
      : _views.caretRectOf(view) ?? (box.localToGlobal(.zero) & box.size);

  void _showCaret(BuildContext context, String? view) {
    final box = context.findRenderObject()! as RenderBox;
    final shown = _shownRect(box, view);
    final local = box.globalToLocal(shown.topLeft) & shown.size;
    final offset = RenderAbstractViewport.of(box)
        .getOffsetToReveal(box, 0.3, rect: local)
        .offset;
    final position = _scroll.position;
    _scroll.jumpTo(
      math.min(
        math.max(offset, position.minScrollExtent),
        position.maxScrollExtent,
      ),
    );
  }

  double _offsetOf(String view, int index, int count) {
    final extent = _scroll.position.maxScrollExtent;
    return switch (_views.tileTops[view]) {
      final top? => math.min(top, extent),
      null => _views.measuredTop(index) ?? extent * index / count,
    };
  }

  @override
  void didUpdateWidget(WorkspacePage old) {
    super.didUpdateWidget(old);
    _review?.agents = widget.agents;
  }

  void _revealMark() {
    if (_revealed != null || widget.marks.isEmpty) return;
    for (final mark in widget.marks) {
      final block = mark.place.block;
      final view = block == null ? null : _viewOf(block, load: true);
      if (view == null) continue;
      _revealed = view;
      return unawaited(_scrollToChange(view));
    }
  }

  void _reveal({bool load = true}) {
    if (widget.version) return _revealMark();
    final review = _review;
    if (review == null) return;
    final action = review.shown?.action;
    if (action == null) return review.anchorAt(null);
    final anchor = review.anchorView;
    if (action == _revealed &&
        anchor != null &&
        _views.indexOf(anchor) != null) {
      return;
    }
    final block = review.marks.marks
        .where((mark) => mark.action == action)
        .firstOrNull
        ?.block;
    final view = block == null
        ? null
        : _viewOf(block, load: load && action != _revealed);
    if (view == null) return review.anchorAt(null);
    final first = action != _revealed;
    _revealed = action;
    review.anchorAt(view);
    if (first) unawaited(_scrollToChange(view));
  }

  String? _viewOf(String block, {required bool load}) {
    final count = _views.count ?? 0;
    for (var index = 0; index < count; index++) {
      final found = load ? _views.at(index) : _views.peek(index);
      if (found case final shown? when shown.block == block) return shown.id;
    }
    return null;
  }

  Future<void> _scrollToChange(String view) async {
    final shown = await _scrollTo(view);
    if (shown != null && shown.mounted) {
      await Scrollable.ensureVisible(shown, alignment: 0.3);
    }
  }

  void _titleChanged() {
    final title = _known;
    if (title == null ||
        _title.renaming ||
        _titleFocus.hasFocus && _title.composing ||
        widget.row != null && _title.unwritten) {
      return;
    }
    _title.show(title);
    _views.find.replaceFirst(title);
  }

  void _readied() {
    if (!mounted) return;
    setState(() {});
    _enterText();
  }

  late var _entering = widget.row != null && widget.open.fresh;

  void _enterText() {
    if (!_entering || _views.count == null || !_views.ready.value) return;
    _entering = false;
    afterBuild(_intoText);
  }

  KeyEventResult _titleKey(KeyEvent event) {
    if (event is KeyUpEvent ||
        !_title.controller.value.composing.isCollapsed ||
        !_plain) {
      return .ignored;
    }
    if (event.logicalKey == .escape &&
        widget.row != null &&
        (widget.row!.discard() || _title.unwritten)) {
      _title.show(_stored);
      return .handled;
    }
    if (event.logicalKey == .tab) {
      final choices = _choices.currentState;
      if (choices == null) return .ignored;
      choices.enter();
      return .handled;
    }
    if (event.logicalKey != .enter && event.logicalKey != .arrowDown) {
      return .ignored;
    }
    if ((_views.leaving || _views.adding) && event.logicalKey == .enter) {
      return .handled;
    }
    _intoText();
    return .handled;
  }

  void _intoText() {
    if (_views.textFrom(0, 1) case final first?) {
      _views.moveCaret(Caret(first.id, 0));
    } else if ((_views.count ?? 0) == 0) {
      _tailTapped();
    } else {
      _views.caretAfter(-1, sectionFirst: true);
    }
  }

  Widget get _commentsButton => CommentsButton(_comments!);

  Future<void> _showWriting(PageComments comments) async {
    if (await _toHeading(comments)) _keepWritingVisible();
  }

  Size? _viewport;

  Widget _watchViewport(Widget child) => LayoutBuilder(
    builder: (_, box) {
      if (_viewport != box.biggest) {
        _viewport = box.biggest;
        final composer = _comments?.composer.currentContext?.findRenderObject();
        if (composer is RenderSliver && composer.geometry?.visible == true) {
          afterBuild(_keepWritingVisible);
        }
      }
      return child;
    },
  );

  void _keepWritingVisible() {
    if (!(_comments?.writing.hasFocus ?? false)) return;
    if (_comments?.composer.currentContext case final box? when box.mounted) {
      unawaited(Scrollable.ensureVisible(box, alignment: 0.85));
    }
  }

  Future<bool> _toHeading(PageComments comments) async {
    for (var tries = 0; tries < 3; tries++) {
      final heading = comments.heading.currentContext;
      if (heading == null || !heading.mounted) return false;
      await Scrollable.ensureVisible(heading, alignment: 0.1);
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted) return false;
    }
    return true;
  }

  void _showComment() {
    final comments = _comments;
    final wanted = widget.state.commentReveal.value;
    if (comments == null ||
        !comments.loaded ||
        _views.count == null ||
        wanted?.page != widget.open.page) {
      return;
    }
    widget.state.commentReveal.value = null;
    if (comments.find(wanted!.comment)) {
      afterBuild(() => unawaited(_scrollToComment(comments)));
    }
  }

  Future<void> _scrollToComment(PageComments comments) async {
    if (!await _toHeading(comments)) return;
    for (var tries = 0; tries < 200; tries++) {
      if (!mounted || !_scroll.hasClients) return;
      if (comments.foundAt.currentContext case final shown?
          when shown.mounted) {
        return Scrollable.ensureVisible(shown, alignment: 0.3);
      }
      final position = _scroll.position;
      if (position.pixels >= position.maxScrollExtent) return;
      _scroll.jumpTo(
        math.min(
          position.pixels + position.viewportDimension,
          position.maxScrollExtent,
        ),
      );
      await WidgetsBinding.instance.endOfFrame;
    }
  }

  VoidCallback? get _write =>
      _views.arranging.value || widget.closed ? null : _tailTapped;

  Widget _end(Widget child) {
    final last = (_views.count ?? 0) - 1;
    if (_write == null || last < 0) return child;
    final view = _views.peek(last);
    if (view == null) return child;
    return MediaDropZone(
      views: _views,
      view: view,
      index: last,
      atEnd: true,
      child: child,
    );
  }

  void _tailTapped() {
    final count = _views.count ?? 0;
    if (count == 0) {
      final editor = _firstLine.currentState?.editor;
      if (editor != null) {
        editor.place((para: 0, offset: 0));
        editor.focus.requestFocus();
      }
    } else {
      _views.caretAfter(count - 1);
    }
  }

  Widget _withFullBoard(Widget page) => ListenableBuilder(
    listenable: .merge([_views.fullBoard, widget.state.webEmbeds.full]),
    builder: (context, _) {
      final board = _views.fullBoard.value;
      final full = widget.state.webEmbeds.full.value;
      final embed = full?.page == _views.page ? full : null;
      return Listener(
        behavior: .translucent,
        onPointerDown: (event) {
          if (_views.rangePress != event.pointer) {
            _views.blockRange.value = null;
          }
          _comments?.attend(pressed: true);
        },
        onPointerSignal: (_) => _views.find.cancelPlacement(),
        onPointerPanZoomStart: (_) => _views.find.cancelPlacement(),
        onPointerUp: (_) => _comments?.attend(pressed: false),
        onPointerCancel: (_) => _comments?.attend(pressed: false),
        child: Stack(
          children: [
            Visibility(
              visible: board == null && embed == null,
              maintainState: true,
              child: page,
            ),
            if (embed != null)
              Positioned.fill(
                child: WebEmbedView(
                  embeds: widget.state.webEmbeds,
                  embed: embed,
                  full: true,
                ),
              ),
            if (board != null)
              Positioned.fill(
                child: DrawingFullScreen(
                  key: ValueKey('full ${board.id}'),
                  views: _views,
                  view: board,
                ),
              ),
          ],
        ),
      );
    },
  );

  Widget _column(
    Widget child, {
    double maxWidth = readingWidth,
    AlignmentGeometry alignment = .center,
  }) => Align(
    alignment: alignment,
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: maxWidth),
      child: child,
    ),
  );

  Widget _withUploads(
    BridgeView view,
    int index,
    Widget block, {
    required bool wide,
    required bool flow,
  }) {
    final dropped = MediaDropZone(
      key: PageViews.takesCaret(view) ? null : _views.keyFor(view.id),
      views: _views,
      view: view,
      index: index,
      child: widget.version
          ? block
          : ReviewMarked(view: view.id, block: view.block, child: block),
    );
    final framed = ValueListenableBuilder(
      valueListenable: _views.uploads,
      builder: (context, uploads, child) => Column(
        crossAxisAlignment: .stretch,
        children: [
          for (final upload in uploads)
            if (index == 0 && upload.after == null)
              UploadRow(upload, key: ObjectKey(upload)),
          child!,
          for (final upload in uploads)
            if (upload.after == view.id)
              UploadRow(upload, key: ObjectKey(upload)),
        ],
      ),
      child: KeyedSubtree(
        key: const ValueKey('block'),
        child: flow
            ? FlowSlot(views: _views, view: view, index: index, child: dropped)
            : dropped,
      ),
    );
    if (view.kind != .section) return wide ? framed : _column(framed);
    return _column(framed, alignment: wide ? .centerLeft : .center);
  }

  Widget _block(
    BridgeView view,
    int index, {
    required bool wide,
    bool flow = false,
    bool keyed = true,
  }) {
    final block = _marked(
      view,
      _withUploads(
        view,
        index,
        switch (view.kind) {
          .section => SectionBlock(
            key: _views.keyFor(view.id),
            views: _views,
            view: view,
            index: index,
          ),
          .database => TableBlock(
            key: ValueKey(
              view.tables.isEmpty ? view.block : view.tables.join(' '),
            ),
            views: _views,
            view: view,
          ),
          .code => CodeBlock(
            key: _views.keyFor(view.id),
            views: _views,
            view: view,
            index: index,
          ),
          .media => MediaBlock(
            views: _views,
            view: view,
            readsFiles: !widget.version,
          ),
          .whiteboard => WhiteboardBlock(views: _views, view: view),
          .calculation => CalculationBlock(views: _views, view: view),
          .chart => ChartBlock(views: _views, view: view),
          .embed => WebEmbedBlock(
            views: _views,
            view: view,
            loads: !widget.version,
          ),
          .math => MathBlock(
            key: _views.keyFor(view.id),
            views: _views,
            view: view,
          ),
          .app => AppBlock(
            key: GlobalObjectKey(_views.keyFor(view.id)),
            views: _views,
            view: view,
            agents: widget.agents,
          ),
          .conversation =>
            (widget.version ? null : widget.conversation)?.call(_views, view) ??
                ConversationReference(views: _views, view: view),
          _ => BlockPlaceholder(kind: view.kindName),
        },
        wide: wide,
        flow: flow,
      ),
    );
    return KeyedSubtree(
      key: keyed ? ValueKey(view.id) : null,
      child: view.kind != .section
          ? block
          : Column(
              crossAxisAlignment: .stretch,
              children: [
                if (index > 0 && _views.peek(index - 1)?.kind == .section)
                  const SectionDivider(),
                block,
              ],
            ),
    );
  }

  Widget _marked(BridgeView view, Widget child) {
    if (widget.marks.isEmpty || view.kind == .section) return child;
    final marks = widget.marks
        .where(
          (mark) =>
              mark.place.block == view.block ||
              view.tables.contains(mark.place.block),
        )
        .toList();
    if (marks.isEmpty) return child;
    final own = marks.where(
      (mark) => mark.place.row == null && mark.place.field == null,
    );
    final told = own.any((mark) => mark.before == null)
        ? changedSpan(changeLook(context.ws, .added), 'Added')
        : own.any((mark) => mark.after == null)
        ? changedSpan(changeLook(context.ws, .removed), 'Removed')
        : TextSpan(
            text:
                '${counted(marks.length, 'change')} here, listed under '
                '“Changes”',
          );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Text.rich(
          told,
          key: ValueKey('mark ${view.block}'),
          style: smallStyle(context.ws.textMuted),
        ),
        child,
      ],
    );
  }

  Widget? _retitled(WsPalette ws) {
    final rename = widget.marks
        .where(
          (mark) =>
              mark.place.page == widget.open.page && mark.place.block == null ||
              mark.place.row != null &&
                  mark.place.row == widget.open.row &&
                  mark.place.field == widget.row?.title,
        )
        .firstOrNull;
    if (rename == null) return null;
    return ValueChange(
      before: rename.before ?? '',
      after: rename.after ?? '',
      style: Theme.of(context).textTheme.displaySmall,
    );
  }

  var _titleHovered = false;

  Widget _titled(BuildContext context, Widget title) => MouseRegion(
    onEnter: (_) => setState(() => _titleHovered = true),
    onExit: (_) => setState(() => _titleHovered = false),
    child: ListenableBuilder(
      listenable: widget.state.pages(widget.open.area),
      builder: (context, _) {
        final icon =
            widget.deleted?.icon ?? widget.state.iconOf(widget.open.page);
        if (widget.row case final row?) {
          return Column(
            crossAxisAlignment: .stretch,
            children: [
              const SizedBox(height: WsMetrics.sizeButton),
              row.titled(context, title),
            ],
          );
        }
        title = _title.marked(() => _stored, title);
        if (icon.isEmpty) {
          return Column(
            crossAxisAlignment: .start,
            children: [
              SizedBox(
                height: WsMetrics.sizeButton,
                child: widget.version
                    ? null
                    : Align(
                        alignment: .centerStart,
                        child: PageIconButton(
                          state: widget.state,
                          page: widget.open.page,
                          icon: icon,
                          shown:
                              _titleHovered ||
                              _title.controller.text.isEmpty && !_unsaved,
                        ),
                      ),
              ),
              title,
            ],
          );
        }
        return Row(
          crossAxisAlignment: .start,
          children: [
            Padding(
              padding: const .only(right: WsMetrics.space2),
              child: widget.version
                  ? PageIcon(
                      icon,
                      size: WsMetrics.fsDisplay,
                      color: context.ws.text,
                    )
                  : PageIconButton(
                      state: widget.state,
                      page: widget.open.page,
                      icon: icon,
                      shown: true,
                    ),
            ),
            Expanded(child: title),
          ],
        );
      },
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (_views.count == 0 && _firstAdopted) {
      _firstLine = GlobalKey<SectionBlockState>(debugLabel: 'first-line');
      _firstAdopted = false;
    }
    final page = Column(
      crossAxisAlignment: .stretch,
      children: [
        if (widget.closed)
          ?widget.header?.call(const SizedBox.shrink())
        else if (!widget.version)
          ValueListenableBuilder(
            valueListenable: _views.arranging,
            builder: (context, arranging, _) => arranging
                ? ArrangeBar(views: _views, title: _title.controller.text)
                : widget.header?.call(_commentsButton) ??
                      _Breadcrumb(
                        state: widget.state,
                        open: widget.open,
                        comments: _commentsButton,
                        onArrange: _views.startArranging,
                        outline: _views.outline,
                      ),
          ),
        ListenableBuilder(
          listenable: _views.find,
          builder: (context, _) => _views.find.shown
              ? Align(
                  alignment: Alignment.centerRight,
                  child: FileFindBar(
                    find: _views.find,
                    hint: 'Find in the document',
                    onClose: _closeFind,
                  ),
                )
              : const SizedBox.shrink(),
        ),
        if (_review case final review?) ReviewBanner(review: review),
        ValueListenableBuilder(
          valueListenable: widget.state.problem,
          builder: (context, problem, _) => problem == null
              ? const SizedBox.shrink()
              : Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space7),
                  child: WarningNotice(problem, danger: true),
                ),
        ),
        Expanded(
          child: Stack(
            children: [
              Positioned.fill(
                child: WheelPage(
                  scroll: _scroll,
                  child: ExcludeFocus(
                    excluding: widget.closed,
                    child: _watchViewport(_withDrop(_content(ws))),
                  ),
                ),
              ),
              if (!widget.closed && !widget.version)
                Positioned.fill(
                  child: OutlineView(outline: _views.outline, scroll: _scroll),
                ),
              if (_review case final review?)
                ReviewLayer(review: review, scroll: _scroll),
            ],
          ),
        ),
      ],
    );
    return ValueListenableBuilder(
      valueListenable: _tree,
      builder: (context, pages, child) => PageLanguage(
        language: pages.byId(widget.open.page)?.spelling,
        next: (from, language, current) =>
            nextSpelling(context, _views, from, language, current, () async {
              final title = prose(_title.controller.text, const []);
              if (title.trim().isEmpty) return false;
              final hit = (await checker.check(title, language)).firstOrNull;
              if (hit == null || !current() || !context.mounted) return false;
              final announced = underKey(
                title,
                now: () => prose(_title.controller.text, const []),
                write: () {
                  _scroll.jumpTo(0);
                  _titleFocus.requestFocus();
                  _title.controller.selection = TextSelection(
                    baseOffset: hit.range.start,
                    extentOffset: hit.range.end,
                  );
                  return announceSpelling(
                    context,
                    hit.range.textInside(title),
                    hit.language,
                  );
                },
              );
              await announced;
              return announced != null;
            }),
        child: child!,
      ),
      child: CallbackShortcuts(
        bindings: Fixed.findInDocument.bind([_views.find.start]),
        child: FindOnPage(
          notifier: _views.find,
          child: switch (_review) {
            final review? => ReviewScope(review: review, child: page),
            null => page,
          },
        ),
      ),
    );
  }

  Widget _line({required bool offers}) => SectionBlock(
    key: _firstLine,
    views: _views,
    view: null,
    index: 0,
    placeholder: widget.row != null
        ? 'Type to write, or / for Blocks.'
        : offers && !_inFirstLine
        ? null
        : 'Type to write.',
    onCreated: (view) {
      _views.adoptKey(view, _firstLine);
      _firstAdopted = true;
    },
  );

  Widget _start() => ListenableBuilder(
    listenable: .merge([_title.controller, _views.arranging, _views.uploads]),
    builder: (context, _) {
      final choices = _blank
          ? FocusTraversalOrder(
              order: const NumericFocusOrder(1),
              child: StartChoices(
                key: _choices,
                state: widget.state,
                area: widget.open.area,
                parent: _parent,
                page: widget.open.page,
                sessions: widget.sessions,
                onLeave: _titleFocus.requestFocus,
              ),
            )
          : null;
      final below = _inFirstLine && !_penned;
      return FocusTraversalGroup(
        policy: OrderedTraversalPolicy(),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            if (!below) ?choices,
            FocusTraversalOrder(
              key: const ValueKey('first line focus'),
              order: const NumericFocusOrder(2),
              child: Focus(
                canRequestFocus: false,
                skipTraversal: true,
                includeSemantics: false,
                onFocusChange: (inside) => setState(() {
                  _inFirstLine = inside;
                  _penned &= inside;
                }),
                child: BlankLineInk(
                  views: _views,
                  onPen: () => setState(() => _penned |= !_inFirstLine),
                  child: _line(offers: choices != null),
                ),
              ),
            ),
            if (below) ?choices,
            ?widget.row?.start(context, _views),
          ],
        ),
      );
    },
  );

  Widget _withDrop(Widget content) => ListenableBuilder(
    listenable: .merge([_views, _title.controller, _views.arranging]),
    builder: (context, _) => Stack(
      fit: .expand,
      children: [
        ImportDrop(
          state: widget.state,
          area: widget.open.area,
          parent: _parent,
          page: widget.state.unsaved.holds(widget.open.page)
              ? null
              : widget.open.page,
          here: () => mounted && _blank,
          enabled: _blank,
          onOver: (over) => setState(() => _dropping = over),
          child: content,
        ),
        if (_dropping)
          const DropHint(
            icon: LucideIcons.fileText,
            text: 'Drop Markdown or .csv files to import them',
          ),
      ],
    ),
  );

  Widget _flow() => _Blocks(
    key: _blocks,
    writing: _comments?.writing,
    itemCount: _views.count ?? 0,
    findChildIndexCallback: (key) =>
        _views.indexOf((key as ValueKey<String>).value),
    itemBuilder: (context, index) {
      final view = _views.at(index);
      if (view == null) {
        return const SizedBox(height: WsMetrics.lhProse);
      }
      return HoverRegion(
        key: ValueKey(view.id),
        onHover: (over, _) => _views.hover(view.id, over),
        child: Padding(
          padding: const .only(left: _contentStart),
          child: _Floor(
            floor: view.kind == .embed ? null : _views.floorOf(view.id),
            onSize: (size) => _views.measured(view.id, size),
            onAttach: (box) => _views.placed(view.id, box),
            onDetach: (box) => _views.unplaced(view.id, box),
            child: _block(view, index, wide: false, flow: true, keyed: false),
          ),
        ),
      );
    },
  );

  Widget _content(WsPalette ws) => _withFullBoard(
    ListenableBuilder(
      listenable: .merge([_views, _views.ready, _views.arranging]),
      builder: (context, _) => CustomScrollView(
        controller: _scroll,
        slivers: [
          SliverPadding(
            padding: const .fromLTRB(
              _contentStart,
              _titleTop,
              WsMetrics.reviewMargin,
              _titleBottom,
            ),
            sliver: SliverToBoxAdapter(
              child: _column(
                maxWidth: _views.arranged || _views.arranging.value
                    ? arrangedWidth
                    : readingWidth,
                Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    if (!widget.version && widget.meta == null)
                      PageLines(views: _views, area: widget.open.area),
                    _titled(
                      context,
                      _retitled(ws) ??
                          Semantics(
                            label: _unsaved
                                ? 'New Page in '
                                      '${widget.state.areaName(widget.open.area)}. '
                                      'Title'
                                : 'Title',
                            child: NameKeys(
                              builder: (keys) => Spelling(
                                keys: keys,
                                text: _title.controller,
                                pageIndex: -1,
                                focus: _titleFocus,
                                builder: (spelling) => TextField(
                                  spellCheckConfiguration:
                                      spelling.configuration,
                                  contextMenuBuilder: spelling.toolbar,
                                  key: const Key('page-title'),
                                  controller: _title.controller,
                                  focusNode: _titleFocus,
                                  maxLines: null,
                                  readOnly:
                                      widget.row != null &&
                                      widget.row!.rename == null,
                                  keyboardType: .text,
                                  inputFormatters: [
                                    keys,
                                    FilteringTextInputFormatter.deny(
                                      RegExp(r'[\n\r]'),
                                      replacementString: ' ',
                                    ),
                                  ],
                                  style: Theme.of(context)
                                      .textTheme
                                      .displaySmall,
                                  decoration: .collapsed(
                                    hintText: untitled,
                                    hintStyle: TextStyle(color: ws.textFaint),
                                  ),
                                ),
                              ),
                            ),
                          ),
                    ),
                    if (widget.meta case final meta?)
                      meta
                    else if (!widget.version)
                      if (widget.row?.written ?? true)
                        PageEdited(
                          views: _views,
                          area: widget.open.area,
                          table: widget.open.rowOf,
                          agents: widget.agents,
                        )
                      else
                        const PageNotEdited(),
                    ?widget.row?.fields(context, _intoText),
                  ],
                ),
              ),
            ),
          ),
          SliverPadding(
            padding: .fromLTRB(
              _views.count == 0 || _views.arranged || _views.arranging.value
                  ? _contentStart
                  : 0,
              0,
              WsMetrics.reviewMargin,
              0,
            ),
            sliver: SliverIgnorePointer(
              ignoring: widget.closed,
              sliver: SliverMainAxisGroup(
                slivers: [
                  if (_views.count == 0 && !widget.closed)
                    SliverToBoxAdapter(
                      key: const ValueKey('first line'),
                      child: _column(_start()),
                    ),
                  if (_views.arranged || _views.arranging.value)
                    ArrangedPage(
                      key: const ValueKey('arranged'),
                      views: _views,
                      block: _block,
                      whileLoading: _blocks.currentContext == null
                          ? null
                          : _flow(),
                    )
                  else
                    _flow(),
                ],
              ),
            ),
          ),
          if (widget.below case final below?)
            SliverToBoxAdapter(
              child: Padding(
                padding: const .only(
                  left: _contentStart,
                  right: WsMetrics.reviewMargin,
                ),
                child: _column(SizedBox(width: double.infinity, child: below)),
              ),
            ),
          if (_comments case final comments?) ...[
            SliverToBoxAdapter(
              child: _end(
                TapButton(
                  key: const Key('page end'),
                  focusable: false,
                  label: _write == null ? null : 'Write at the end',
                  onTap: _write,
                  child: const SizedBox(
                    width: .infinity,
                    height: _beforeComments + WsMetrics.space8,
                  ),
                ),
              ),
            ),
            SliverPadding(
              padding: const .only(
                left: _contentStart,
                right: WsMetrics.reviewMargin,
              ),
              sliver: Focus(
                canRequestFocus: false,
                skipTraversal: true,
                includeSemantics: false,
                onFocusChange: comments.focusMoved,
                onKeyEvent: comments.onKey,
                child: CommentsSliver(
                  comments: comments,
                  agents: widget.agents,
                  column: _column,
                ),
              ),
            ),
          ],
          SliverLayoutBuilder(
            builder: (context, constraints) => SliverToBoxAdapter(
              child: _end(
                TapButton(
                  key: const Key('page-tail'),
                  label: _write == null ? null : 'Write at the end',
                  onTap: _write,
                  child: SizedBox(
                    width: .infinity,
                    height: math.max(
                      constraints.viewportMainAxisExtent -
                          constraints.precedingScrollExtent,
                      WsMetrics.lhProse,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}

const double _beforeComments = 64;
const double _narrowHeader = 400;
const double _contentStart = 40;
const double _titleTop = 6;
const pageTitleTop = _titleTop + WsMetrics.sizeButton;
const double _titleBottom = 14;

class _Blocks({
  super.key,
  required final FocusNode? writing,
  required super.itemCount,
  required super.findChildIndexCallback,
  required super.itemBuilder,
}) extends SliverList {
  this : super.builder();

  @override
  RenderSliverList createRenderObject(BuildContext context) => _BlockList(
    writing,
    childManager: context as SliverMultiBoxAdaptorElement,
  );
}

class _BlockList(final FocusNode? writing, {required super.childManager})
    extends RenderSliverList {
  int? _index;
  bool Function()? _live;
  var _tops = <RenderBox, Rect>{};

  void seek(int index, bool Function() live) {
    if (firstChild == null ||
        index >= indexOf(firstChild!) - childCount &&
            index <= indexOf(lastChild!) + childCount) {
      return;
    }
    _index = index;
    _live = live;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    final index = _index;
    final live = _live;
    _index = null;
    _live = null;
    if (index != null && live!() && index < childManager.childCount) {
      collectGarbage(childCount, 0);
      addInitialChild(
        index: index,
        layoutOffset: index == 0
            ? 0
            : constraints.scrollOffset +
                  constraints.viewportMainAxisExtent * 0.3,
      );
    }
    super.performLayout();
    if (geometry!.scrollOffsetCorrection != null) {
      _tops.clear();
      return;
    }
    final offset = constraints.scrollOffset;
    final before = _tops;
    _tops = {};
    double? shift;
    for (var block = firstChild; block != null; block = childAfter(block)) {
      final top = childScrollOffset(block)!;
      _tops[block] = Offset(0, top) & block.size;
      if (shift == null &&
          index == null &&
          offset > 0 &&
          writing?.hasFocus != true) {
        if (before[block] case final old? when old.bottom > offset) {
          shift = top - old.top;
        }
      }
    }
    if (shift != null && shift.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(
        scrollOffsetCorrection: math.max(-offset, shift),
      );
    }
  }
}

class const _Floor({
  required final Size? floor,
  required final ValueChanged<Size> onSize,
  required final ValueChanged<RenderBox> onAttach,
  required final ValueChanged<RenderBox> onDetach,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderFloor(floor, onSize, onAttach, onDetach);

  @override
  void updateRenderObject(BuildContext context, _RenderFloor renderObject) {
    renderObject
      ..floor = floor
      ..onSize = onSize
      ..onAttach = onAttach
      ..onDetach = onDetach;
  }
}

class _RenderFloor(
  var Size? _floor,
  var ValueChanged<Size> onSize,
  var ValueChanged<RenderBox> onAttach,
  var ValueChanged<RenderBox> onDetach,
) extends RenderProxyBox {
  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    onAttach(this);
  }

  @override
  void detach() {
    onDetach(this);
    super.detach();
  }

  set floor(Size? value) {
    if (value == _floor) return;
    _floor = value;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    final width = constraints.maxWidth;
    child!.layout(
      BoxConstraints(
        minWidth: width,
        maxWidth: width,
        maxHeight: constraints.maxHeight,
      ),
      parentUsesSize: true,
    );
    final natural = Size(width, child!.size.height);
    onSize(natural);
    if (_floor case final floor?
        when floor.width != width || floor.height <= natural.height) {
      _floor = null;
    }
    size = constraints.constrain(_floor ?? natural);
  }
}

class const _Breadcrumb({
  required final WorkspaceState state,
  required final OpenPage open,
  required final Widget comments,
  required final VoidCallback onArrange,
  required final PageOutline outline,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      key: const Key('page-header'),
      height: WsMetrics.rowHeader,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space6,
        end: 10,
      ),
      alignment: .centerStart,
      child: DefaultTextStyle.merge(
        style: const TextStyle(
          fontSize: WsMetrics.fsCompact,
          height: WsMetrics.lhCompact / WsMetrics.fsCompact,
        ),
        child: ListenableBuilder(
          listenable: .merge([
            state.areas,
            state.tables,
            state.pages(open.area),
            state.rowPages,
          ]),
          builder: (context, _) {
            final shown = state.pages(open.area).value.byId(open.page);
            final parent =
                shown?.parent ?? state.unsaved.placeOf(open.page)?.parent;
            final title = shown?.title ?? state.rowPages[open.page]?.title;
            final table = state.tables.value.byId(open.rowOf);
            final ofRow = open.rowOf != null;
            final template = shown?.template ?? false;
            return LayoutBuilder(
              builder: (context, constraints) {
                final unsaved = state.unsaved.holds(open.page);
                final share =
                    constraints.maxWidth * (table == null ? 0.3 : 0.2);
                final narrow = constraints.maxWidth < _narrowHeader;
                return Row(
                  children: [
                    Flexible(
                      flex: narrow ? 3 : 0,
                      child: ConstrainedBox(
                        constraints: BoxConstraints(maxWidth: share),
                        child: OneLine(
                          state.templates.holding(open.area, open.page) != null
                              ? 'Templates'
                              : table == null
                              ? state.pagePath(
                                  open.area,
                                  parent,
                                  includeArea: !narrow || parent == null,
                                )
                              : state.tablePath(
                                  table,
                                  area:
                                      !narrow ||
                                      state.placement(table)?.parent == null,
                                ),
                          TextStyle(color: ws.textMuted),
                        ),
                      ),
                    ),
                    Padding(
                      padding: const .symmetric(horizontal: WsMetrics.space2),
                      child: Text('›', style: TextStyle(color: ws.textMuted)),
                    ),
                    if (table != null) ...[
                      _TableCrumb(
                        table: table,
                        maxWidth: math.min(200, share),
                        onOpen: () => state.openTable(table.id, row: open.row),
                      ),
                      Padding(
                        padding: const .symmetric(horizontal: WsMetrics.space2),
                        child: Text('›', style: TextStyle(color: ws.textMuted)),
                      ),
                    ],
                    PageIcon(state.iconOf(open.page), size: WsMetrics.iconSm),
                    const SizedBox(width: WsMetrics.space2),
                    Expanded(
                      flex: 7,
                      child: OneLine(
                        unsaved ? 'New Page' : titled(title),
                        TextStyle(
                          color: ws.text,
                          fontWeight: WsMetrics.fwMedium,
                        ),
                      ),
                    ),
                    if (!unsaved)
                      MenuButton<VoidCallback>(
                        key: const Key('page menu'),
                        onOpen: outline.read.call,
                        listenable: outline,
                        tooltip: 'More',
                        icon: LucideIcons.ellipsis,
                        onSelected: (run) => run(),
                        entries: (choose) => [
                          if (state.favorites.accepts(open))
                            ...menuEntries([
                              state.favorites.action(open),
                            ], (action) => choose(action.onSelected)),
                          if (outline.headings.isNotEmpty)
                            MenuRow.submenu(
                              label: 'Outline',
                              icon: LucideIcons.listOrdered,
                              submenu: outlineRows(
                                context,
                                outline,
                                (h) => choose(() => outline.jump(h)),
                              ),
                            ),
                          if (!ofRow)
                            MenuRow(
                              key: const Key('duplicate page'),
                              icon: LucideIcons.copy,
                              label: 'Duplicate',
                              onTap: () => choose(
                                () => unawaited(state.duplicatePage(open.page)),
                              ),
                            ),
                          if (!template)
                            MenuRow(
                              key: const Key('save as template'),
                              icon: LucideIcons.filePlus,
                              label: 'Save as template',
                              onTap: () => choose(
                                () =>
                                    unawaited(state.templates.save(open.page)),
                              ),
                            ),
                          MenuRow(
                            key: const Key('copy page link'),
                            icon: LucideIcons.link,
                            label: 'Copy link',
                            onTap: () => choose(
                              () => unawaited(
                                writeClipboard('$pageLink${open.page}'),
                              ),
                            ),
                          ),
                          const MenuDivider(),
                          if (shown != null)
                            ...spellingMenu(
                              shown.spelling,
                              (id) => choose(
                                () => unawaited(
                                  state.apply(
                                    mutation(
                                      .setPageSpelling,
                                      page: open.page,
                                      text: id,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          MenuRow(
                            key: const Key('export markdown'),
                            icon: LucideIcons.fileText,
                            label: 'Export…',
                            onTap: () => choose(
                              () => exportPage(context, state, open.page),
                            ),
                          ),
                          if (!ofRow)
                            MenuRow.custom(
                              key: const Key('protect page'),
                              leading: Icon(
                                LucideIcons.lock,
                                size: WsMetrics.iconSm,
                              ),
                              checked: pageProtected(state, open.page),
                              onTap: () => choose(
                                () => unawaited(
                                  setProtection(
                                    state,
                                    page: open.page,
                                    on: !pageProtected(state, open.page),
                                  ),
                                ),
                              ),
                              child: const Tooltip(
                                message: 'Area grants give only Read; only grants naming it give more',
                                child: Text('Protected'),
                              ),
                            ),
                          const MenuDivider(),
                          if (ofRow) ...[
                            moveToRow(
                              () => choose(
                                () => unawaited(
                                  moveRows(context, state, open.rowOf!, [
                                    open.row!,
                                  ]),
                                ),
                              ),
                            ),
                            MenuRow(
                              key: const Key('delete row'),
                              icon: LucideIcons.trash,
                              label: 'Delete row',
                              danger: true,
                              onTap: () => choose(
                                () => unawaited(
                                  deleteRows(context, state, open.rowOf!, [
                                    open.row!,
                                  ], pages: 1),
                                ),
                              ),
                            ),
                          ] else
                            MenuRow(
                              key: const Key('delete page'),
                              icon: LucideIcons.trash,
                              label: 'Move to Trash',
                              danger: true,
                              onTap: () => choose(
                                () => unawaited(
                                  deletePageAsked(
                                    context,
                                    state,
                                    open.area,
                                    open.page,
                                  ),
                                ),
                              ),
                            ),
                        ],
                      ),
                    comments,
                    if (!unsaved) ...[
                      LiquidIconButton(
                        icon: LucideIcons.clock,
                        tooltip: 'Page history',
                        onPressed: () => state.showHistory(open.page),
                      ),
                      InkButton(
                        key: const Key('arrange'),
                        label: narrow ? 'Arrange' : null,
                        borderRadius: .circular(WsMetrics.radius),
                        onTap: onArrange,
                        child: Tooltip(
                          message: narrow ? 'Arrange' : '',
                          child: Padding(
                            padding: const .symmetric(
                              horizontal: WsMetrics.space2,
                              vertical: WsMetrics.space1,
                            ),
                            child: Row(
                              mainAxisSize: .min,
                              children: [
                                SmallIcon(LucideIcons.layoutGrid, ws.textMuted),
                                if (!narrow) ...[
                                  const SizedBox(width: WsMetrics.space2),
                                  Text(
                                    'Arrange',
                                    style: TextStyle(
                                      fontSize: WsMetrics.fsCompact,
                                      color: ws.textMuted,
                                    ),
                                  ),
                                ],
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ],
                );
              },
            );
          },
        ),
      ),
    );
  }
}

class const _TableCrumb({
  required final BridgeTable table,
  required final double maxWidth,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      link: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: const Key('row page table'),
          behavior: .opaque,
          onTap: onOpen,
          child: Row(
            mainAxisSize: .min,
            children: [
              PageIcon(
                table.icon,
                fallback: LucideIcons.table,
                size: WsMetrics.iconSm,
              ),
              const SizedBox(width: WsMetrics.space2),
              ConstrainedBox(
                constraints: BoxConstraints(maxWidth: maxWidth),
                child: OneLine(
                  titled(table.name),
                  TextStyle(color: ws.textMuted),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
