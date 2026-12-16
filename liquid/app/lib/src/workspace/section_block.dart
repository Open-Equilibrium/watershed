import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../menu.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;
import 'follow.dart';
import 'formula_field.dart';
import 'formula_references.dart';
import 'formula_text.dart';
import 'media_block.dart';
import 'page_views.dart';
import 'paste.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_model.dart';
import 'section/section_outline.dart';
import 'slash_commands.dart';
import 'app_picker.dart';
import 'table_pickers.dart';
import 'focus_gate.dart';
import 'workspace_state.dart';

typedef _Write = Future<void> Function(String block, String view);

class SectionBlock extends StatefulWidget {
  const SectionBlock({
    super.key,
    required this.views,
    required this.view,
    required this.index,
    this.onCreated,
    this.placeholder,
  });

  final PageViews views;

  final BridgeView? view;

  final int index;

  final void Function(String view)? onCreated;

  final String? placeholder;

  @override
  State<SectionBlock> createState() => SectionBlockState();
}

class SectionBlockState extends State<SectionBlock>
    with AutomaticKeepAliveClientMixin<SectionBlock>
    implements ParagraphTail, CaretRect {
  late final model = SectionModel(const [], send: _send);
  var _onFirstLine = false;
  final _editor = GlobalKey<SectionEditorState>();
  final _focus = FocusNode(debugLabel: 'Section');

  String? _block;
  Caret? _wanted;
  String? _view;
  late bool _loaded = widget.view == null;
  final _queue = <Object>[];
  Completer<void>? _writing;
  var _chain = EditChain();
  int _reads = 0;

  StreamSubscription<BridgeChange>? _followed;
  StreamSubscription<String>? _settled;

  final _menu = OverlayPortalController();
  final _formulaCard = OverlayPortalController();
  final _formulaShown = ValueNotifier<_FormulaEdit?>(null);
  FormulaReferences? _formulaRefs;
  ({Pos at, Object request})? _valueAt;
  var _choices = const <SlashCommand>[];
  var _chosen = 0;
  int? _slash;

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  SectionEditorState? get editor => _editor.currentState;

  @override
  void initState() {
    super.initState();
    _onFirstLine = widget.view == null;
    _adopt(widget.view);
    model.addListener(_offer);
    model.addListener(_edited);
    widget.views.caret.addListener(_takeCaret);
    widget.views.ready.addListener(_readied);
    _focus.addListener(_focusChanged);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _takeCaret();
    });
  }

  @override
  void didUpdateWidget(SectionBlock oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.view?.id != _view && widget.view != null) _adopt(widget.view);
  }

  void _adopt(BridgeView? view) {
    if (view == null) return;
    _view = view.id;
    if (_block != view.block) _follow(view.block);
  }

  void _follow(String block) {
    _block = block;
    unawaited(_followed?.cancel());
    unawaited(_settled?.cancel());
    _followed = follow(
      _state.workspace,
      BridgeResource(kind: BridgeResourceKind.block, page: _page, block: block),
    ).listen((_) => unawaited(_read()), onError: _report);
    _settled = widget.views.settled
        .where((settled) => settled == block)
        .listen((_) => unawaited(_read()));
    unawaited(_read());
  }

  @override
  void dispose() {
    unawaited(_followed?.cancel());
    unawaited(_settled?.cancel());
    widget.views.caret.removeListener(_takeCaret);
    widget.views.ready.removeListener(_readied);
    model.removeListener(_offer);
    model.removeListener(_edited);
    _focus.dispose();
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  void _readied() {
    if (mounted) unawaited(_read());
  }

  @override
  bool get wantKeepAlive =>
      _focus.hasFocus || widget.views.caret.value?.view == _view;

  void _focusChanged() {
    updateKeepAlive();
    if (_focus.hasFocus) {
      widget.views.lastFocused = _view;
    } else {
      _closeMenu();
      _wanted = null;
    }
  }

  bool get _idle =>
      _queue.isEmpty &&
      _writing == null &&
      (_block == null || widget.views.pending(_block!) == 0) &&
      editor?.composing == null;

  Future<void> _read() async {
    final block = _block;
    if (block == null) return;
    final read = ++_reads;
    final sent = widget.views.sent(block);
    final BridgeAnswer answer;
    try {
      answer = await _state.read(
        query(BridgeQueryKind.section, page: _page, block: block),
      );
    } on Object catch (error) {
      _report(error);
      return;
    }
    if (!mounted || read != _reads || !_idle) return;
    if (sent != widget.views.sent(block)) return;
    if (answer.section.isEmpty) return;
    _chain = EditChain();
    if (!model.same(answer.section)) model.load(answer.section);
    if (_wanted case final wanted? when wanted.offset <= _length) {
      _wanted = null;
      final editor = this.editor;
      if (editor != null) {
        focusAfterWait(
          wanted.request,
          editor.focus,
          then: () => editor.place(model.at(wanted.offset)),
        );
      }
    }
    if (_valueAt case (:final at, :final request)?) {
      _valueAt = null;
      if (model.valueAt(at) case final value?
          when widget.views.isCurrent(request)) {
        editor?.select((para: value.para, offset: value.end));
      }
    }
    if (!_loaded) {
      setState(() => _loaded = true);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _takeCaret();
      });
    }
    _takeCaret();
  }

  void _send(List<BridgeSectionEdit> edits) {
    _wanted = null;
    _queue.add(edits);
    unawaited(_pump());
    if (_slash != null) _offer();
  }

  void _then(_Write write) {
    _queue.add(write);
    unawaited(_pump());
  }

  @override
  Rect? caretRect() => editor?.caretRect();

  @override
  Future<void> tailParagraph(Object request) async {
    final editor = this.editor;
    if (editor != null) {
      focusAfterWait(
        request,
        editor.focus,
        then: () => editor.place(model.tail()),
      );
      return;
    }
    _then((block, view) => widget.views.tailParagraph(block, view, request));
    await settled();
  }

  Future<void> settled() async {
    for (var writing = _writing; writing != null; writing = _writing) {
      await writing.future;
    }
  }

  Future<void> _pump() async {
    if (_writing != null) return;
    final writing = _writing = Completer<void>();
    _state.track(writing.future);
    final views = widget.views;
    if (_block case final block?) views.trackWrites(block, writing.future);
    try {
      while (_queue.isNotEmpty) {
        if (_block == null) {
          final added = await views.write(
            mutation(BridgeMutationKind.addSection, page: _page, text: ''),
            const [],
          );
          _view = added.view;
          if (mounted) {
            _follow(added.block!);
          } else {
            _block = added.block;
          }
          views.trackWrites(added.block!, writing.future);
          widget.onCreated?.call(added.view!);
        }
        final (block, view) = (_block!, _view!);
        final next = _queue.removeAt(0);
        if (next is _Write) {
          await next(block, view);
          continue;
        }
        final edits = [...next as List<BridgeSectionEdit>];
        while (_queue.isNotEmpty && _queue.first is List<BridgeSectionEdit>) {
          edits.addAll(_queue.removeAt(0) as List<BridgeSectionEdit>);
        }
        await views.write(
          mutation(
            BridgeMutationKind.editSection,
            page: _page,
            block: block,
            edits: edits,
          ),
          [block],
          chain: _chain,
        );
      }
    } on Object {
      _queue.clear();
    } finally {
      _writing = null;
      writing.complete();
      if (_block case final block?) views.reread(block);
    }
  }

  void _takeCaret() {
    updateKeepAlive();
    final caret = widget.views.caret.value;
    if (caret == null ||
        caret.view != _view ||
        caret.kind != BridgeBlockKind.section ||
        !_loaded) {
      return;
    }
    final editor = this.editor;
    if (editor == null) return;
    widget.views.caret.value = null;
    focusAfterWait(
      caret.request,
      editor.focus,
      then: () => editor.place(
        caret.offset > _length
            ? model.end(model.paras.length - 1)
            : model.at(caret.offset),
      ),
    );
    _wanted = caret.offset < caretEnd && caret.offset > _length ? caret : null;
  }

  void _moved() => _wanted = null;

  int get _length => model.flat(model.end(model.paras.length - 1)) - 1;

  void _leave(int by, double? x) {
    final neighbour = widget.views.caretFrom(widget.index + by, by);
    if (neighbour == null) return;
    widget.views.moveCaret(
      Caret(neighbour.id, by < 0 ? caretEnd : 0, kind: neighbour.kind),
    );
  }

  bool _joinAbove() {
    if (widget.index == 0 || _view == null) return false;
    final above = widget.views.peek(widget.index - 1);
    if (above == null || above.kind != BridgeBlockKind.section) return false;
    final request = widget.views.beginRequest();
    _then((block, view) async {
      final length = await widget.views.sectionLength(above.block);
      if (!widget.views.isCurrent(request)) return;
      await widget.views.write(
        mutation(BridgeMutationKind.joinSection, page: _page, view: view),
        [above.block, block],
      );
      await widget.views.land(request, Caret(above.id, length + 1));
    });
    return true;
  }

  void _break(int para) {
    final at = model.marker(para);
    model.cut(para);
    final request = widget.views.beginRequest();
    final window = widget.index + 1;
    _then((block, view) async {
      final applied = await widget.views.write(
        mutation(
          BridgeMutationKind.breakSection,
          page: _page,
          view: view,
          at: at,
        ),
        [block],
      );
      await widget.views.land(request, Caret(applied.view!, 0), window: window);
    });
  }

  void _turnInto(
    int para,
    BridgeBlockKind kind,
    Object request, {
    String? code,
    String? language,
  }) {
    final at = model.marker(para);
    model.cut(para);
    final window = widget.index + 1;
    _then((block, view) async {
      final views = widget.views;
      final applied = await views.write(
        mutation(
          kind == BridgeBlockKind.code
              ? BridgeMutationKind.turnIntoCode
              : BridgeMutationKind.turnIntoMath,
          page: _page,
          view: view,
          at: at,
        ),
        [block],
      );
      final made = applied.block!;
      if (code != null) {
        await views.write(
          mutation(
            BridgeMutationKind.editText,
            page: _page,
            block: made,
            text: code,
          ),
          [made],
        );
      }
      if (language != null && language.isNotEmpty) {
        await views.write(
          mutation(
            BridgeMutationKind.setCodeLanguage,
            page: _page,
            block: made,
            text: language,
          ),
          [made],
        );
      }
      await views.land(
        request,
        Caret(applied.view!, code == null ? 0 : caretEnd, kind: kind),
        window: window,
      );
    });
  }

  int _emptyAt(int para) {
    if (model.paras[para].text.isEmpty) return para;
    return model.split(model.end(para)).para;
  }

  void _insert(int para, Future<void> Function(String? after) add) {
    final at = model.marker(para);
    final last = para == model.paras.length - 1;
    model.cut(para);
    final index = widget.index;
    _then((block, view) async {
      final views = widget.views;
      final stays = index == (views.count ?? 0) - 1;
      String? after = view;
      if (at == 0) {
        after = index == 0 ? null : (await views.viewAt(index - 1))?.id;
      }
      final broken = await views.write(
        mutation(
          BridgeMutationKind.breakSection,
          page: _page,
          view: view,
          at: at,
        ),
        [block],
      );
      await add(after);
      if (!last || stays) return;
      final left = at > 0 ? broken.view : view;
      final blank = at > 0
          ? broken.block != null && await _blankSection(broken.block!)
          : _blankLine;
      if (blank && left != null) {
        await views.write(
          mutation(BridgeMutationKind.removeView, page: _page, view: left),
          const [],
        );
      }
    });
  }

  bool get _blankLine => switch (model.paras) {
    [final only] =>
      only.style == BridgeTextStyle.paragraph && only.text.isEmpty,
    _ => false,
  };

  Future<bool> _blankSection(String block) async {
    final answer = await _state.read(
      query(BridgeQueryKind.section, page: _page, block: block),
    );
    return switch (answer.section) {
      [final only] =>
        only.style == BridgeTextStyle.paragraph &&
            only.runs.every((run) => run.text.isEmpty),
      _ => false,
    };
  }

  void _edited() => widget.views.blockRange.value = null;

  void _extend(int by) {
    final views = widget.views;
    final anchor = _view;
    if (anchor == null) return;
    final from = views.indexOf(views.blockRange.value?.extent ?? anchor);
    final target = from == null ? null : views.peek(from + by);
    if (target == null) return;
    views.blockRange.value = target.id == anchor
        ? null
        : (anchor: anchor, extent: target.id);
  }

  bool _dragged(Offset global) {
    final views = widget.views;
    final anchor = _view;
    final under = views.blockAt(global);
    if (anchor == null || under == null) return false;
    if (under == anchor) {
      views.blockRange.value = null;
      return false;
    }
    views.blockRange.value = (anchor: anchor, extent: under);
    return true;
  }

  KeyEventResult? _rangeKey(KeyEvent event) {
    final views = widget.views;
    final keys = HardwareKeyboard.instance;
    final key = event.logicalKey;
    final handled = KeyEventResult.handled;
    if (key == LogicalKeyboardKey.backspace ||
        key == LogicalKeyboardKey.delete) {
      _state.track(_deleteRange());
      return handled;
    }
    if (key == LogicalKeyboardKey.escape) {
      views.blockRange.value = null;
      final editor = this.editor;
      if (editor != null) editor.select(editor.caret);
      return handled;
    }
    if ((keys.isMetaPressed || keys.isControlPressed) &&
        key == LogicalKeyboardKey.keyC) {
      _state.track(_copyRange());
      return handled;
    }
    final by = switch (key) {
      LogicalKeyboardKey.arrowUp => -1,
      LogicalKeyboardKey.arrowDown => 1,
      _ => null,
    };
    if (by == null) return null;
    if (!keys.isShiftPressed) {
      views.blockRange.value = null;
      return null;
    }
    _extend(by);
    return handled;
  }

  Future<void> _deleteRange() async {
    final views = widget.views;
    final ends = views.rangeEnds();
    if (ends == null) return;
    views.blockRange.value = null;
    await views.write(
      mutation(
        BridgeMutationKind.removeViews,
        page: _page,
        view: ends.first,
        lastView: ends.last,
      ),
      const [],
    );
  }

  Future<void> _copyRange() async {
    final ends = widget.views.rangeEnds();
    if (ends == null) return;
    final markdown = await _state.workspace.markdownOfViews(
      page: _page,
      first: ends.first,
      last: ends.last,
    );
    SectionMarkdown.copied = markdown;
    await writeClipboard(markdown);
  }

  void _offer() {
    final para = _slash;
    if (para == null) return;
    final text = para < model.paras.length ? model.paras[para].text : '';
    final choices = text.startsWith('/')
        ? slashCommandsFor(
            text.substring(1),
            templates: [
              for (final (_, template) in _state.templates)
                if (template.id != _page) template,
            ],
            blank: _onFirstLine && (widget.views.count ?? 0) <= 1,
          )
        : const <SlashCommand>[];
    if (choices.isEmpty || editor?.caret.para != para) return _closeMenu();
    setState(() {
      _choices = choices;
      _chosen = _chosen.clamp(0, choices.length - 1);
    });
  }

  void _openMenu(int para) {
    _slash = para;
    _chosen = 0;
    _offer();
    if (_slash != null) _menu.show();
  }

  void _closeMenu() {
    _slash = null;
    if (_menu.isShowing) _menu.hide();
  }

  void _take(SlashCommand choice) => _state.track(_choose(choice));

  Future<void> _choose(SlashCommand choice) async {
    final para = _slash;
    _closeMenu();
    if (para == null || para >= model.paras.length) return;
    model.delete((para: para, offset: 0), model.end(para));
    editor?.select((para: para, offset: 0));
    if (choice.style case final style?) return model.restyle(para, style);
    if (choice.formula) return editor?.typeText('=');
    final views = widget.views;
    if (choice.template case final template?) {
      return _insert(para, (after) async {
        await views.write(
          mutation(
            BridgeMutationKind.insertTemplate,
            page: _page,
            after: after,
            template: template,
          ),
          const [],
        );
      });
    }
    switch (choice.block) {
      case BridgeBlockKind.code || BridgeBlockKind.math:
        return _turnInto(para, choice.block!, views.beginRequest());
      case BridgeBlockKind.media:
        final picked = await _pickFiles();
        if (picked.isEmpty || !mounted) return;
        return _insert(para, (after) => addMedia(views, picked, after: after));
      case BridgeBlockKind.whiteboard:
        final request = views.beginRequest();
        return _insert(para, (after) async {
          final added = await views.write(
            mutation(
              BridgeMutationKind.addWhiteboardBlock,
              page: _page,
              after: after,
            ),
            const [],
          );
          views.focusBoard.value = (view: added.view, request: request);
        });
      case BridgeBlockKind.chart || BridgeBlockKind.calculation:
        final kind = choice.block == BridgeBlockKind.chart
            ? BridgeMutationKind.addChartBlock
            : BridgeMutationKind.addCalculationBlock;
        return _insert(para, (after) async {
          await views.write(
            mutation(kind, page: _page, after: after),
            const [],
          );
        });
      case BridgeBlockKind.app:
        final app = await pickApp(
          context,
          _state,
          page: _page,
          request: views.beginRequest(),
        );
        if (app == null || !mounted) return;
        return _insert(para, (after) async {
          await views.write(
            mutation(
              BridgeMutationKind.addAppView,
              page: _page,
              after: after,
              block: app.id,
              text: app.name,
            ),
            const [],
          );
        });
      default:
    }
    TableChoice? picked;
    if (choice.block == BridgeBlockKind.database) {
      picked = await pickTable(
        context,
        _state,
        choice.layout,
        request: views.beginRequest(),
        beginRequest: views.beginRequest,
      );
      if (picked == null || !mounted) return;
    }
    final request = picked?.request ?? views.beginRequest();
    final window = widget.index + 1;
    _insert(para, (after) async {
      final added = await views.write(switch (picked) {
        (table: final table?, :final tabs, request: _) => mutation(
          BridgeMutationKind.addTableView,
          page: _page,
          after: after,
          block: table.id,
          text: table.name,
          tabs: tabs,
        ),
        _ => mutation(
          BridgeMutationKind.addDatabaseBlock,
          page: _page,
          after: after,
          text: '',
          layout: choice.layout,
        ),
      }, const []);
      if (!mounted || _focus.hasFocus) {
        await views.land(request, Caret(added.view!, 0), window: window);
      }
    });
  }

  Future<List<MediaSource>> _pickFiles() async {
    try {
      return await MediaPlatform.pickFiles();
    } on Object catch (error) {
      _state.report('Liquid could not open the file dialog: $error');
      return const [];
    }
  }

  KeyEventResult _key(KeyEvent event) {
    if (!widget.views.ready.value) return KeyEventResult.handled;
    if (isPaste(event)) {
      _state.track(_paste());
      return KeyEventResult.handled;
    }
    if (widget.views.blockRange.value != null) {
      final handled = _rangeKey(event);
      if (handled != null) return handled;
    }
    if (!_menu.isShowing) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      _closeMenu();
      return KeyEventResult.handled;
    }
    return Picker(
      count: _choices.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => _take(_choices[index]),
    ).key(event);
  }

  Future<void> _paste() async {
    final views = widget.views;
    final request = views.beginRequest();
    final Pasted pasted;
    try {
      pasted = await readClipboard();
    } on Object catch (error) {
      _state.report('Liquid could not read the clipboard: $error');
      return;
    }
    final editor = this.editor;
    if (!mounted || editor == null || !views.isCurrent(request)) return;
    if (pasted.files.isNotEmpty || pasted.image != null) {
      final image = pasted.image;
      final sources = image != null
          ? [MediaSource.bytes('Pasted image.png', image)]
          : await sourcesAt(_state, pasted.files);
      if (sources.isEmpty || !mounted || !views.isCurrent(request)) return;
      return _insert(
        _emptyAt(editor.caret.para),
        (after) => addMedia(views, sources, after: after),
      );
    }
    if (pasted.code case final code?) {
      return _turnInto(
        _emptyAt(editor.caret.para),
        BridgeBlockKind.code,
        request,
        code: code,
        language: pasted.language,
      );
    }
    final text = pasted.text;
    if (_state.copiedView case final copied?
        when copied.text == text && copied.change == pasted.change) {
      await settled();
      if (!mounted || !views.isCurrent(request)) return;
      if (await views.pasteCopy(copied, _view)) return;
      if (!mounted) return;
      _state.copiedView = null;
    }
    if (_state.copiedBlock case final copied?
        when copied.text == text && copied.change == pasted.change) {
      await settled();
      if (!mounted || !views.isCurrent(request)) return;
      if (await views.pasteBlock(copied, _view)) return;
      if (!mounted) return;
      _state.copiedBlock = null;
    }
    if (text == null || text.isEmpty || !mounted || !views.isCurrent(request)) {
      return;
    }
    final items = SectionMarkdown.pasted(text.replaceAll('\r\n', '\n'));
    if (items case [final only] when only.kind != BridgePastedKind.paragraph) {
      return _turnInto(
        _emptyAt(editor.caret.para),
        only.kind == BridgePastedKind.code
            ? BridgeBlockKind.code
            : BridgeBlockKind.math,
        request,
        code: only.text,
        language: only.language,
      );
    }
    if (items.length > 1 &&
        items.any((item) => item.kind != BridgePastedKind.paragraph)) {
      return _pasteBlocks(editor, text, request);
    }
    final page = liquidReference(text.trim())?.page;
    editor.paste(
      text,
      linkTitle:
          pasted.linkTitle ??
          (page == null
              ? null
              : switch (_state.titleOf(page)) {
                  '' => untitled,
                  final title => title,
                }),
    );
  }

  void _pasteBlocks(SectionEditorState editor, String text, Object request) {
    if (!editor.collapsed) {
      final (a, b) = editor.ordered;
      editor.select(model.delete(a, b));
    }
    var para = editor.caret.para;
    if (editor.caret.offset > 0) para = model.split(editor.caret).para;
    final at = model.marker(para);
    if (at > 0) model.cut(para);
    final window = widget.index + 1;
    _then((block, view) async {
      final applied = await widget.views.write(
        mutation(
          BridgeMutationKind.pasteMarkdown,
          page: _page,
          view: view,
          at: at,
          text: text,
        ),
        [block],
      );
      await widget.views.land(request, Caret(applied.view!, 0), window: window);
    });
  }

  void _formulaAt(Pos at, Rect rect) => unawaited(
    _openFormula(
      _FormulaEdit(at: at, rect: rect, request: widget.views.beginRequest()),
    ),
  );

  void _editFormula(ValueRun run, Rect rect) => unawaited(
    _openFormula(
      _FormulaEdit(
        at: (para: run.para, offset: run.start),
        rect: rect,
        request: widget.views.beginRequest(),
        run: run,
      ),
    ),
  );

  Future<void> _openFormula(_FormulaEdit shown) async {
    _formulaRefs ??= await loadFormulaReferences(_state);
    if (!mounted || !widget.views.isCurrent(shown.request)) return;
    _formulaShown.value = shown;
    _formulaCard.show();
  }

  void _closeFormula() {
    _formulaCard.hide();
    _formulaShown.value = null;
  }

  void _backFromFormula() {
    _closeFormula();
    _focus.requestFocus();
  }

  void _keepEquals() {
    final shown = _formulaShown.value;
    _backFromFormula();
    if (shown == null) return;
    model.insert(shown.at, '= ', const {});
    editor?.select((para: shown.at.para, offset: shown.at.offset + 2));
  }

  void _commitFormula(String formula) {
    final shown = _formulaShown.value;
    if (shown == null) return;
    final run = shown.run;
    final at = run == null ? shown.at : (para: run.para, offset: run.start);
    if (formula.isEmpty) {
      if (run != null) {
        model.send([
          edit(
            BridgeSectionEditKind.splice,
            at: model.flat((para: run.para, offset: run.start)),
            end: model.flat((para: run.para, offset: run.end)),
          ),
        ]);
      }
      return;
    }
    model.send([
      if (run != null)
        edit(
          BridgeSectionEditKind.splice,
          at: model.flat((para: run.para, offset: run.start)),
          end: model.flat((para: run.para, offset: run.end)),
        ),
      edit(BridgeSectionEditKind.value, at: model.flat(at), text: formula),
    ]);
    _valueAt = (at: at, request: widget.views.beginRequest());
  }

  void _openLink(String url) {
    if (liquidReference(url) case (:final page, block: _)) {
      if (!_state.openPageById(page)) {
        _state.report('This Page is no longer in the Workspace.');
      }
      return;
    }
    unawaited(Links.browse(url));
  }

  void _jump(int para) {
    final editor = this.editor;
    if (editor == null) return;
    focusAfterWait(
      widget.views.beginRequest(),
      editor.focus,
      then: () => editor.place((para: para, offset: 0)),
    );
  }

  void _toggleToDo() {
    final editor = this.editor;
    if (editor == null) return;
    final para = editor.caret.para;
    final style = model.paras[para].style;
    if (style == BridgeTextStyle.todo || style == BridgeTextStyle.done) {
      model.restyle(
        para,
        style == BridgeTextStyle.done
            ? BridgeTextStyle.todo
            : BridgeTextStyle.done,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    if (!_loaded) return const SizedBox(height: WsMetrics.lhProse);
    Widget editor = SectionEditor(
      key: _editor,
      model: model,
      focusNode: _focus,
      beginRequest: () => widget.views.beginRequest(),
      placeholder: widget.placeholder,
      onMove: _moved,
      onLeave: _leave,
      onJoinAbove: _joinAbove,
      onBreak: _break,
      onSlash: _openMenu,
      onTurnInto: (para, kind) =>
          _turnInto(para, kind, widget.views.beginRequest()),
      onKey: _key,
      onLink: _openLink,
      onFormula: _formulaAt,
      onValue: _editFormula,
      onReport: _state.report,
      onExtend: _extend,
      onDragOut: _dragged,
    );
    editor = OverlayPortal(
      controller: _formulaCard,
      overlayChildBuilder: (context) => ValueListenableBuilder<_FormulaEdit?>(
        valueListenable: _formulaShown,
        builder: (context, edit, _) {
          if (edit == null) return const SizedBox.shrink();
          return Positioned(
            left: edit.rect.left,
            top: edit.rect.bottom + 4,
            child: _FormulaCard(
              edit: edit,
              references: _formulaRefs,
              onCommit: _commitFormula,
              onDone: _closeFormula,
              onBack: _backFromFormula,
              onSpace: edit.run == null ? _keepEquals : null,
            ),
          );
        },
      ),
      child: editor,
    );
    editor = CallbackShortcuts(
      bindings: Keymap.of(context).bind({Command.toggleToDo: _toggleToDo}),
      child: editor,
    );
    return AnchoredMenu(
      controller: _menu,
      height: SlashCommands.heightFor(_choices),
      gap: 0,
      menu: (context) => SlashCommands(
        choices: _choices,
        chosen: _chosen,
        onChoose: _take,
        onHover: (index) => setState(() => _chosen = index),
      ),
      child: Padding(
        padding: const EdgeInsets.only(bottom: WsMetrics.space1),
        child: Stack(
          children: [
            editor,
            Positioned(
              top: 0,
              right: 0,
              child: SectionOutline(model: model, onJump: _jump),
            ),
          ],
        ),
      ),
    );
  }
}

class _FormulaEdit {
  const _FormulaEdit({
    required this.at,
    required this.rect,
    required this.request,
    this.run,
  });

  final Pos at;
  final Rect rect;
  final Object request;
  final ValueRun? run;
}

class _FormulaCard extends StatelessWidget {
  const _FormulaCard({
    required this.edit,
    required this.references,
    required this.onCommit,
    required this.onDone,
    required this.onBack,
    this.onSpace,
  });

  final _FormulaEdit edit;
  final FormulaReferences? references;
  final void Function(String formula) onCommit;
  final VoidCallback onDone;
  final VoidCallback onBack;
  final VoidCallback? onSpace;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final known = references;
    final formula = edit.run?.formula ?? '';
    return Container(
      width: 320,
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.canvas,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        border: Border.all(color: ws.border),
      ),
      child: FormulaField(
        key: ValueKey('section formula ${edit.at.para} ${edit.at.offset}'),
        focusRequest: edit.request,
        formula: formula,
        names: tokenNames(
          formula,
          (ids, _) => (known?.names ?? const <Suggestion>[])
              .where((shown) => shown.reference?.token == '{${ids.join('.')}}')
              .firstOrNull
              ?.name,
        ),
        known: () => [
          ...?known?.names,
          for (final name in formulaFunctions) Suggestion(name, 'Function'),
        ],
        linked: (token) => known?.links[token],
        onCommit: (text) async => onCommit(text),
        onBack: onBack,
        onDone: onDone,
        always: true,
        onSpace: onSpace,
      ),
    );
  }
}

class SectionDivider extends StatelessWidget {
  const SectionDivider({super.key = const Key('section-divider')});

  @override
  Widget build(BuildContext context) => Container(
    height: 1,
    margin: const EdgeInsets.symmetric(vertical: WsMetrics.space4),
    color: context.ws.border,
  );
}
