import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/cells.dart' show cellsForTable;
import '../rust/api/markdown.dart' show BridgePasted;
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'web/web_embed_view.dart';
import 'web/web_engine.dart';
import 'app_picker.dart';
import 'block_insert.dart';
import 'explorer.dart' show untitled;
import 'follow.dart';
import 'formula_field.dart';
import 'formula_references.dart';
import 'formula_text.dart';
import 'history_dialog.dart' show LiveFocusNode;
import 'kept_read.dart';
import 'media_block.dart';
import 'page_block.dart';
import 'page_table_paste.dart';
import 'page_views.dart';
import 'paste.dart';
import 'region.dart';
import 'row_offer.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_model.dart';
import 'slash_commands.dart';
import 'table_pickers.dart';
import 'workspace_state.dart';

const readBackPause = Duration(milliseconds: 400);

typedef _Write = Future<void> Function(String block, String view);

class const SectionBlock({
  super.key,
  required final PageViews views,
  required final BridgeView? view,
  required final int index,
  final void Function(String view)? onCreated,
  final String? placeholder,
}) extends StatefulWidget {
  @override
  State<SectionBlock> createState() => SectionBlockState();
}

class SectionBlockState()
    extends State<SectionBlock>
    with AutomaticKeepAliveClientMixin<SectionBlock>
    implements CaretRect, ParagraphTail {
  late final model = SectionModel(const [], send: _send);
  late final VoidCallback _finished;
  var _onFirstLine = false;
  final _editor = GlobalKey<SectionEditorState>();
  final _focus = LiveFocusNode(debugLabel: 'Section');

  String? _block;
  Caret? _wanted;
  String? _view;
  late bool _loaded = widget.view == null;
  final _queue = <Object>[];
  Completer<void>? _writing;
  var _chain = EditChain();
  final _loads = ValueNotifier<int>(0);
  int _reads = 0;
  Timer? _pause;

  BlockWatch? _changes;
  String _values = '';
  late final _files = FollowedSources(_state, changed: () {}, failed: _report);
  KeptRead<BridgeParagraph>? _kept;

  final _rows = GlobalKey<RowOfferState>();
  final _menu = OverlayPortalController();
  final _formulaCard = OverlayPortalController();
  final _formulaShown = ValueNotifier<_FormulaEdit?>(null);
  FormulaReferences? _formulaRefs;
  Pos? _valueAt;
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
    _finished = _state.finishing.add(model.settle);
    widget.views.caret.addListener(_takeCaret);
    widget.views.state.pendingPlacementsDropped.addListener(_forgetPending);
    widget.views.ready.addListener(_readied);
    _loads.addListener(_placeAfterLoad);
    _state.webEmbeds.addListener(_redraw);
    _focus.addListener(_focusChanged);
    afterBuild(_takeCaret);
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
    _changes?.dispose();
    _kept = KeptRead(
      _state.workspace.sectionReader(page: _page, block: block),
      (part) => part.paragraphs,
    );
    _values = '';
    _changes = BlockWatch(
      widget.views,
      block,
      _written,
      _report,
      changed: _changed,
    );
    unawaited(_read());
  }

  void _changed() {
    if (!_current) unawaited(_read());
  }

  Future<void> _written() async {
    if (_current && (_pause?.isActive ?? false)) return;
    await _read();
  }

  bool get _current => _changes?.seen.current ?? false;

  @override
  void dispose() {
    _pause?.cancel();
    _changes?.dispose();
    _files.dispose();
    _state.webEmbeds.removeListener(_redraw);
    _kept?.dispose();
    widget.views.caret.removeListener(_takeCaret);
    widget.views.state.pendingPlacementsDropped.removeListener(_forgetPending);
    widget.views.ready.removeListener(_readied);
    _loads.dispose();
    model.removeListener(_offer);
    model.removeListener(_edited);
    _finished();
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
      _rows.currentState?.close();
      _wanted = null;
    }
  }

  bool get _idle =>
      _queue.isEmpty &&
      _writing == null &&
      (_block == null || widget.views.pending(_block!) == 0);

  Future<void> _read() async {
    final block = _block;
    if (block == null || _writing != null) return;
    _pause?.cancel();
    final read = ++_reads;
    final seen = _changes!.seen;
    final announced = seen.announced;
    final sent = widget.views.sent(block);
    final List<BridgeParagraph> stored;
    try {
      stored = await _kept!();
      _state.readSucceeded();
    } on Object catch (error) {
      _report(error);
      return;
    }
    if (!mounted || read != _reads || !_idle) return;
    if (sent != widget.views.sent(block)) return;
    if (stored.isEmpty) return;
    _chain = EditChain();
    seen.shows(announced);
    model.load(stored);
    unawaited(_computeValues(block, stored));
    if (!_loaded) {
      setState(() => _loaded = true);
      widget.views.outline.discover();
    }
    _loads.value++;
  }

  Future<void> _computeValues(
    String block,
    List<BridgeParagraph> stored,
  ) async {
    final values = [
      for (final paragraph in stored)
        for (final run in paragraph.runs)
          for (final mark in run.marks)
            if (mark.kind == .value) '${mark.formula}\n${mark.shown}',
    ].join('\n');
    if (values == _values) return;
    _values = values;
    try {
      final read = await _state.workspace.valuesShown(
        page: _page,
        block: block,
      );
      if (!mounted || block != _block) return;
      _files.sync([
        for (final source in read) BridgeResource(kind: .source, block: source),
      ]);
    } on Object catch (error) {
      _report(error);
    }
  }

  void _send(List<BridgeSectionEdit> edits) {
    _wanted = null;
    _queue.add(edits);
    unawaited(_pump());
    if (_slash != null) _offer();
  }

  void _then(_Write write) {
    model.endComposition();
    _queue.add(write);
    unawaited(_pump());
  }

  @override
  Rect? caretRect() => editor?.caretRect();

  Future<void> settled() async {
    for (var writing = _writing; writing != null; writing = _writing) {
      await writing.future;
    }
  }

  bool _keepsText(BridgeSectionEdit edit) => switch (edit.kind) {
    .style || .mark || .unmark || .clear || .indent || .callout => true,
    .splice || .insert || .split || .value || .append => false,
  };

  Future<void> _pump() async {
    if (_writing != null) return;
    _pause?.cancel();
    var typed = true;
    final writing = _writing = Completer<void>();
    _state.track(writing.future);
    final views = widget.views;
    if (_block case final block?) views.trackWrites(block, writing.future);
    try {
      while (_queue.isNotEmpty) {
        if (_block == null) {
          typed = false;
          final added = await views.write(
            mutation(.addSection, page: _page, text: ''),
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
          typed = false;
          await next(block, view);
          continue;
        }
        final edits = [...next as List<BridgeSectionEdit>];
        while (_queue.isNotEmpty && _queue.first is List<BridgeSectionEdit>) {
          edits.addAll(_queue.removeAt(0) as List<BridgeSectionEdit>);
        }
        try {
          await views.write(
            mutation(.editSection, page: _page, block: block, edits: edits),
            [block],
            chain: _chain,
            shownIn: _changes?.seen,
          );
        } on Object {
          if (!edits.every(_keepsText)) rethrow;
          typed = false;
          _chain = EditChain();
          continue;
        }
        typed &= edits.every((edit) => edit.kind != .value);
      }
    } on Object {
      typed = false;
      _queue.clear();
    } finally {
      _writing = null;
      writing.complete();
      if (typed && mounted && _current) {
        _pause = Timer(readBackPause, () => unawaited(_read()));
      } else if (_block case final block?) {
        views.reread(block);
      }
    }
  }

  void _takeCaret() {
    updateKeepAlive();
    if (!_loaded) return;
    final editor = this.editor;
    if (editor == null) return;
    final caret = widget.views.caret.value;
    if (caret != null) {
      if (caret.view != _view || caret.kind != .section) {
        _wanted = null;
        return;
      }
      widget.views.caret.value = null;
      _wanted = caret;
    }
    final wanted = _wanted;
    if (wanted == null) return;
    if (wanted.mention case final mark?) {
      _wanted = null;
      editor.returnToName(mark);
      return;
    }
    if (wanted.heading case final heading?) {
      _wanted = null;
      var index = model.paras.indexWhere((p) => p.id == heading.paragraph);
      if (index < 0) index = heading.line.clamp(0, model.paras.length - 1);
      model.unfold(index);
      editor.focus.requestFocus();
      editor.place((para: index, offset: 0));
      return;
    }
    final held = wanted.offset > _length && wanted.offset < caretEnd;
    final start = model.at(wanted.offset);
    final word = wanted.select;
    if (word != null &&
        (held ||
            model.hidden[start.para] ||
            !model.paras[start.para].text.startsWith(word, start.offset))) {
      _wanted = null;
      return;
    }
    editor.focus.requestFocus();
    editor.select(
      start,
      word == null ? null : model.at(wanted.offset + word.length),
    );
    _wanted = held ? wanted : null;
  }

  void _placeAfterLoad() {
    afterBuild(() {
      if (_valueAt case final at?) {
        _valueAt = null;
        if (model.valueAt(at) case final value?) {
          editor?.select((para: value.para, offset: value.end));
        }
      }
      _takeCaret();
    });
  }

  void _moved() {
    _wanted = null;
    _rows.currentState?.moved();
  }

  @override
  bool tailParagraph() {
    final editor = this.editor;
    if (editor == null) return false;
    editor.focus.requestFocus();
    editor.place(model.tail());
    return true;
  }

  int get _length => model.flat(model.end(model.paras.length - 1)) - 1;

  void _leave(int by) {
    final neighbour = widget.views.caretFrom(widget.index + by, by);
    if (neighbour == null) return;
    widget.views.moveCaret(
      Caret(neighbour.id, by < 0 ? caretEnd : 0, kind: neighbour.kind),
    );
  }

  bool _joinAbove() {
    if (widget.index == 0 || _view == null) return false;
    final above = widget.views.peek(widget.index - 1);
    if (above == null || above.kind != .section) return false;
    _then((block, view) async {
      final length = await widget.views.sectionLength(above.block);
      await widget.views.write(
        mutation(.joinSection, page: _page, view: view),
        [above.block, block],
      );
      widget.views.seekTo(Caret(above.id, length + 1));
    });
    return true;
  }

  void _break(int para) {
    final at = model.marker(para);
    model.cut(para);
    final id = newId();
    final window = widget.index + 1;
    widget.views.seekTo(Caret(id, 0), window: window);
    _then((block, view) async {
      await widget.views.write(
        mutation(.breakSection, page: _page, view: view, at: at, id: id),
        [block],
      );
    });
  }

  void _turnInto(
    int para,
    BridgeBlockKind kind, {
    String? code,
    String? language,
  }) {
    final at = model.marker(para);
    model.cut(para);
    final id = newId();
    final window = widget.index + 1;
    _then((block, view) async {
      final views = widget.views;
      final applied = await views.write(
        mutation(
          kind == .code ? .turnIntoCode : .turnIntoMath,
          page: _page,
          view: view,
          at: at,
          id: id,
        ),
        [block],
      );
      final made = applied.block!;
      if (code != null) {
        await views.write(
          mutation(.editText, page: _page, block: made, text: code),
          [made],
        );
      }
      if (language != null && language.isNotEmpty) {
        await views.write(
          mutation(.setCodeLanguage, page: _page, block: made, text: language),
          [made],
        );
      }
      views.seekTo(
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
    final blankOnly = _blankLine;
    model.cut(para);
    final index = widget.index;
    _then((block, view) async {
      final views = widget.views;
      final stays = index >= (views.count ?? 0) - 1;
      String? after = view;
      if (at == 0) {
        after = index == 0 ? null : (await views.viewAt(index - 1))?.id;
      }
      final broken = blankOnly
          ? null
          : await views.write(
              mutation(.breakSection, page: _page, view: view, at: at),
              [block],
            );
      await add(after);
      if (!last || stays) return;
      final left = at > 0 ? broken?.view : view;
      final blank = at > 0
          ? broken?.block != null && await _blankSection(broken!.block!)
          : _blankLine;
      if (blank && left != null) {
        await views.write(
          mutation(.removeView, page: _page, view: left),
          const [],
        );
      }
    });
  }

  bool get _blankLine => switch (model.paras) {
    [final only] => only.style == .paragraph && only.text.isEmpty,
    _ => false,
  };

  Future<bool> _blankSection(String block) async {
    final answer = await _state.read(
      query(.section, page: _page, block: block),
    );
    return switch (answer.section) {
      [final only] =>
        only.style == .paragraph && only.runs.every((run) => run.text.isEmpty),
      _ => false,
    };
  }

  void _redraw() => setState(() {});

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
    if (key == .backspace || key == .delete) {
      _state.track(_deleteRange());
      return handled;
    }
    if (key == .escape) {
      views.blockRange.value = null;
      final editor = this.editor;
      if (editor != null) editor.select(editor.caret);
      return handled;
    }
    if ((keys.isMetaPressed || keys.isControlPressed) && key == .keyC) {
      _state.track(_copyRange());
      return handled;
    }
    final by = switch (key) {
      .arrowUp => -1,
      .arrowDown => 1,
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
        .removeViews,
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
    await SectionMarkdown.copy(markdown);
  }

  void _offer() {
    final para = _slash;
    if (para == null) return;
    final text = para < model.paras.length ? model.paras[para].text : '';
    final choices = text.startsWith('/')
        ? slashCommandsFor(
            text.substring(1),
            templates: [
              for (final template in _state.templates.usableIn(
                _state.templates.holdingPage(_page),
              ))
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
    if (choice.callout) return model.callOut(para);
    if (choice.style case final style?) return model.restyle(para, style);
    if (choice.formula) return editor?.typeText('=');
    final views = widget.views;
    if (choice.template case final template?) {
      return _insert(para, (after) => views.insertTemplate(template, after));
    }
    switch (choice.block) {
      case .code || .math:
        return _turnInto(para, choice.block!);
      case .media:
        final picked = await _pickFiles();
        if (picked.isEmpty || !mounted) return;
        return _insert(para, (after) => addMedia(views, picked, after: after));
      case .whiteboard || .conversation:
        final added = newId();
        views.focusBlock.value = added;
        return _insert(
          para,
          (after) =>
              views.addBlock(addedBlocks[choice.block]!, after, id: added),
        );
      case .embed:
        final link = await pickLink(context, embed: true);
        if (link == null || !mounted) return;
        return _insert(para, (after) => views.addEmbed(link, after));
      case .chart || .calculation:
        return _insert(
          para,
          (after) => views.addBlock(addedBlocks[choice.block]!, after),
        );
      case .app:
        final app = await pickApp(context, _state, page: _page);
        if (app == null || !mounted) return;
        return _insert(para, (after) => views.addAppView(app, after));
      default:
    }
    TableChoice? picked;
    if (choice.block == .database) {
      picked = await pickTable(context, _state, choice.layout, page: _page);
      if (picked == null || !mounted) return;
    }
    final id = newId();
    final window = widget.index + 1;
    _insert(para, (after) async {
      final added = await views.addTable(picked, choice.layout, after, id: id);
      if (!mounted || _focus.hasFocus) {
        views.seekTo(Caret(added.view!, 0), window: window);
      }
    });
  }

  LinkChoice _linkOf(LinkRun run) => (
    title: model.paras[run.para].text.substring(run.start, run.end),
    url: run.url,
  );

  void _openHere(LinkRun run, String paragraph) => unawaited(
    _state.webEmbeds.openHere(_page, _block!, paragraph, _linkOf(run)),
  );

  void _showAsEmbed(LinkRun run) {
    final link = _linkOf(run);
    if (!canEmbed(embed: embedOf(link))) return _state.report(cannotEmbed);
    if (link.title == model.paras[run.para].text.trim()) {
      model.delete((para: run.para, offset: 0), model.end(run.para));
    }
    _insert(_emptyAt(run.para), (after) => widget.views.addEmbed(link, after));
  }

  Widget? _under(String paragraph) {
    final embed = _state.webEmbeds.under(_page, paragraph);
    return embed == null
        ? null
        : WebEmbedView(embeds: _state.webEmbeds, embed: embed);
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
    if (!widget.views.ready.value) return .handled;
    if (isPaste(event)) {
      _state.track(_paste());
      return .handled;
    }
    if (widget.views.blockRange.value != null) {
      final handled = _rangeKey(event);
      if (handled != null) return handled;
    }
    if (_rows.currentState?.key(event) == .handled) {
      return .handled;
    }
    if (!_menu.isShowing) return .ignored;
    if (event.logicalKey == .escape) {
      _closeMenu();
      return .handled;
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
    final at = this.editor?.selection;
    final Pasted pasted;
    try {
      pasted = await readClipboard();
      await SectionMarkdown.check(pasted);
    } on Object catch (error) {
      _state.report('Liquid could not read the clipboard: $error');
      return;
    }
    final table = pasted.text == null && pasted.html == null
        ? null
        : await cellsForTable(clipboard: cellsOf(pasted));
    final editor = this.editor;
    if (!mounted || editor == null) return;
    if (at != null) editor.select(at.base, at.extent);
    if (pasted.files.isNotEmpty || pasted.image != null) {
      final image = pasted.image;
      final sources = image != null
          ? [MediaSource.bytes('Pasted image.png', image)]
          : await sourcesAt(_state, pasted.files);
      if (sources.isEmpty || !mounted) return;
      return _insert(
        _emptyAt(editor.caret.para),
        (after) => addMedia(views, sources, after: after),
      );
    }
    if (pasted.code case final code?) {
      return _turnInto(
        _emptyAt(editor.caret.para),
        .code,
        code: code,
        language: pasted.language,
      );
    }
    final text = pasted.text;
    if (_state.copiedView case final copied?
        when copied.text == text && copied.change == pasted.change) {
      await settled();
      if (!mounted) return;
      if (await views.pasteCopy(copied, _view)) return;
      if (!mounted) return;
      _state.copiedView = null;
    }
    if (_state.copiedBlock case final copied?
        when copied.text == text && copied.change == pasted.change) {
      await settled();
      if (!mounted) return;
      if (await views.pasteBlock(copied, _view)) return;
      if (!mounted) return;
      _state.copiedBlock = null;
    }
    if (table != null) {
      final region = regionIn(context);
      return _insert(
        _emptyAt(editor.caret.para),
        (after) =>
            pasteTable(widget.views, table, region, text: text, after: after),
      );
    }
    if (text == null || text.isEmpty || !mounted) return;
    final items = SectionMarkdown.pasted(text.replaceAll('\r\n', '\n'));
    if (items case [final only] when only.kind != .paragraph) {
      return _turnInto(
        _emptyAt(editor.caret.para),
        only.kind == .code ? .code : .math,
        code: only.text,
        language: only.language,
      );
    }
    if (items.length > 1 && items.any((item) => item.kind != .paragraph)) {
      return _pasteBlocks(editor, text, items);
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

  void _pasteBlocks(
    SectionEditorState editor,
    String text,
    List<BridgePasted> items,
  ) {
    final (a, b) = editor.ordered;
    final at = model.flat(a);
    final delete = model.flat(b) - at;
    final own = SectionMarkdown.copied(text)?.own;
    final kind = switch (items.last.kind) {
      .code => BridgeBlockKind.code,
      .math => BridgeBlockKind.math,
      _ => BridgeBlockKind.section,
    };
    var last = widget.index;
    for (final (index, item) in items.indexed) {
      if (item.kind != .paragraph ||
          index > 0 && items[index - 1].kind != .paragraph) {
        last++;
      }
    }
    _then((block, view) async {
      final applied = await widget.views.write(
        mutation(
          .pasteMarkdown,
          page: _page,
          view: view,
          at: at,
          delete: delete,
          text: own ?? text,
          on: own != null,
        ),
        [block],
      );
      widget.views.seekTo(
        Caret(applied.view!, applied.at!, kind: kind),
        window: last,
      );
    });
  }

  void _formulaAt(Pos at, Rect rect) =>
      unawaited(_openFormula(_FormulaEdit(at: at, rect: rect)));

  void _editFormula(ValueRun run, Rect rect) => unawaited(
    _openFormula(
      _FormulaEdit(
        at: (para: run.para, offset: run.start),
        rect: rect,
        run: run,
      ),
    ),
  );

  Object? _formulaOpening;

  void _forgetPending() {
    _formulaOpening = null;
    _valueAt = null;
  }

  Future<void> _openFormula(_FormulaEdit shown) async {
    final opening = _formulaOpening = Object();
    _formulaRefs ??= await loadFormulaReferences(_state, page: _page);
    if (!mounted || _formulaOpening != opening) return;
    _formulaOpening = null;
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
        model.write([
          edit(
            .splice,
            at: model.flat((para: run.para, offset: run.start)),
            end: model.flat((para: run.para, offset: run.end)),
          ),
        ]);
      }
      return;
    }
    model.write([
      if (run != null)
        edit(
          .splice,
          at: model.flat((para: run.para, offset: run.start)),
          end: model.flat((para: run.para, offset: run.end)),
        ),
      edit(.value, at: model.flat(at), text: formula),
    ]);
    _valueAt = at;
  }

  Future<void> _openPage(String page) async {
    if (!await _state.openPageById(page)) {
      _state.report('This Page is no longer in the Workspace.');
    }
  }

  void _openLink(String url) {
    if (liquidReference(url) case (:final page, block: _)) {
      unawaited(_openPage(page));
      return;
    }
    if (url.startsWith(tableLink)) {
      final id = url.substring(tableLink.length);
      if (_state.tables.value.any((table) => table.id == id)) {
        _state.openTable(id);
      } else {
        _state.report('This Table is no longer in the Workspace.');
      }
      return;
    }
    if (sourceReference(url) case (:final source, :final list, :final tab)) {
      if (!_state.openSourceTab(source, list, tab)) {
        _state.report('This Source is no longer in the Workspace.');
      }
      return;
    }
    unawaited(Links.open(url));
  }

  void _toggleToDo() {
    final editor = this.editor;
    if (editor == null) return;
    final para = editor.caret.para;
    final style = model.paras[para].style;
    if (style == .todo || style == .done) {
      model.restyle(para, style == .done ? .todo : .done);
    }
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    if (!_loaded) return const SizedBox(height: WsMetrics.lhProse);
    Widget editor = SectionEditor(
      key: _editor,
      workspace: _state,
      comments: widget.views.comments,
      view: () => _view,
      model: model,
      pageIndex: widget.index,
      focusNode: _focus,
      placeholder: widget.placeholder,
      onMove: _moved,
      onLeave: _leave,
      onJoinAbove: _joinAbove,
      onBreak: _break,
      onSlash: _openMenu,
      onTyped: () => _rows.currentState?.typed(),
      onTurnInto: _turnInto,
      onKey: _key,
      onLink: _openLink,
      onFormula: _formulaAt,
      onValue: _editFormula,
      onReport: _state.report,
      onExtend: _extend,
      onDragOut: _dragged,
      onOpenHere: WebEngine.here ? _openHere : null,
      onShowAsEmbed: _showAsEmbed,
      under: _under,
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
      bindings: Keymap.of(context).bind({.toggleToDo: _toggleToDo}),
      child: editor,
    );
    editor = RowOffer(
      key: _rows,
      state: _state,
      model: model,
      editor: () => this.editor,
      child: editor,
    );
    return AnchoredMenu(
      controller: _menu,
      anchor: caretRect,
      width: 300,
      height: SlashCommands.heightFor(_choices),
      gap: 0,
      menu: (context) => SlashCommands(
        choices: _choices,
        chosen: _chosen,
        onChoose: _take,
        onHover: (index) => setState(() => _chosen = index),
      ),
      child: Padding(
        padding: const .only(bottom: WsMetrics.space1),
        child: editor,
      ),
    );
  }
}

class const _FormulaEdit({
  required final Pos at,
  required final Rect rect,
  final ValueRun? run,
});

class const _FormulaCard({
  required final _FormulaEdit edit,
  required final FormulaReferences? references,
  required final void Function(String formula) onCommit,
  required final VoidCallback onDone,
  required final VoidCallback onBack,
  final VoidCallback? onSpace,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final known = references;
    final formula = edit.run?.formula ?? '';
    return Container(
      width: 320,
      padding: const .all(WsMetrics.space2),
      decoration: roundedBox(ws.card, border: ws.border),
      child: FormulaField(
        key: ValueKey('section formula ${edit.at.para} ${edit.at.offset}'),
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

class const SectionDivider({super.key = const Key('section-divider')})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    height: 1,
    margin: const .symmetric(vertical: WsMetrics.space4),
    color: context.ws.border,
  );
}
