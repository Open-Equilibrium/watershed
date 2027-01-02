import 'dart:async';

import 'package:flutter/gestures.dart' show TapGestureRecognizer;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/semantics.dart' show SemanticsBinding;

import '../after_build.dart';
import '../editing/text_change.dart';
import '../owns.dart';
import '../pasted_html.dart';
import '../menu.dart';
import '../rust/api/cells.dart' show cellsForTable;
import '../rust/api/markdown.dart' show BridgePasted;
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/paste_keys.dart';
import '../text.dart' show messageOf;
import '../theme/theme.dart';
import '../told.dart';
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
import 'undo_scope.dart' show LiveFocusNode;
import 'kept_read.dart';
import 'media_block.dart';
import 'page_block.dart';
import 'page_table_paste.dart';
import 'page_views.dart';
import 'page_writing.dart';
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
    with Owns, AutomaticKeepAliveClientMixin<SectionBlock>
    implements CaretRect, ParagraphTail {
  late final model = SectionModel(const [], send: _send);
  late final VoidCallback _finished;
  var _onFirstLine = false;
  final _editor = GlobalKey<SectionEditorState>();
  final _focus = LiveFocusNode(debugLabel: 'Section');

  String? _block;
  Caret? _wanted;
  TapGestureRecognizer? _loadingTap;
  Offset? _loadingClick;
  String? _view;
  late bool _loaded = widget.view == null;
  late final _views = widget.views;
  late PageDraft _draft = _newDraft();

  PageDraft _newDraft() => PageDraft(_views, _block, _view)
    ..seen = _changes?.seen
    ..saved = _saved
    ..created = _created;

  void _created(String block, String view) {
    _view = view;
    _follow(block);
    widget.onCreated?.call(view);
  }

  void _saved(bool typed) {
    _swap();
    if (typed && _current && _draft.version != 0) {
      _pause = Timer(readBackPause, () => unawaited(_read()));
    }
  }

  late final _loads = own(ValueNotifier<int>(0));
  int _reads = 0;
  Timer? _pause;

  BlockWatch? _changes;
  String _values = '';
  late final _files = FollowedSources(_state, changed: () {}, failed: _report);
  KeptRead<BridgeParagraph>? _kept;

  final _rows = GlobalKey<RowOfferState>();
  final _menu = OverlayPortalController();
  final _formulaCard = OverlayPortalController();
  late (ValueRun, Rect) _formulaShown;
  FormulaReferences? _formulaRefs;
  Pos? _valueAt;
  var _choices = const <SlashCommand>[];
  var _chosen = 0;
  int? _slash;

  WorkspaceState get _state => _views.state;
  String get _page => _views.page;
  SectionEditorState? get editor => _editor.currentState;

  @override
  void initState() {
    super.initState();
    _onFirstLine = widget.view == null;
    _adopt(widget.view);
    listen(model, _offer);
    listen(_views.find, () {
      if (_views.find.shown || model.preview == null) return;
      model.preview = null;
      final active = editor;
      if (active == null) return;
      var line = active.caret.para;
      if (!model.hidden[line]) return;
      while (model.hidden[line]) {
        line--;
      }
      active.select(model.end(line));
    });
    listen(model, _edited);
    model.onSplice = _splice;
    _finished = _state.finishing.add(model.settle);
    _views.caret.addListener(_takeCaret);
    _views.state.pendingPlacementsDropped.addListener(_forgetPending);
    _views.ready.addListener(_readied);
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
    _kept?.dispose();
    _kept = KeptRead(
      _state.workspace.sectionReader(page: _page, block: block),
      (part) => part.paragraphs,
    );
    _values = '';
    _changes = BlockWatch(_views, block, _written, _report, changed: _changed);
    if (_draft.block != block) {
      _detach();
      _draft = _newDraft();
    }
    _draft.seen = _changes!.seen;
    unawaited(_read());
  }

  void _detach() {
    _state.submissions.removeWhere((_, draft) => draft == _draft);
    _draft
      ..created = null
      ..saved = null;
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
    _loadingTap?.dispose();
    _pause?.cancel();
    _detach();
    _changes?.dispose();
    _files.dispose();
    _state.webEmbeds.removeListener(_redraw);
    _kept?.dispose();
    _views.caret.removeListener(_takeCaret);
    _views.state.pendingPlacementsDropped.removeListener(_forgetPending);
    _views.ready.removeListener(_readied);
    _finished();
    _focus.dispose();
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) _state.readFailedFor(_block, error);
  }

  void _readied() {
    if (mounted) unawaited(_read());
  }

  @override
  bool get wantKeepAlive =>
      _focus.hasFocus || _views.caret.value?.view == _view;

  void _focusChanged() {
    updateKeepAlive();
    if (_focus.hasFocus) {
      _views.lastFocused = _view;
    } else {
      _closeMenu();
      _rows.currentState?.close();
      _wanted = null;
    }
  }

  bool get _idle =>
      _draft.writing == null &&
      (_block == null || _views.pending(_block!) == 0);

  Future<void> _read() async {
    final block = _block;
    if (block == null || _draft.writing != null) return;
    _pause?.cancel();
    final read = ++_reads;
    final seen = _changes!.seen;
    final announced = seen.announced;
    final sent = _views.sent(block);
    final List<BridgeParagraph> stored;
    try {
      stored = await _kept!();
      _views.state.readSucceeded(_block);
    } on Object catch (error) {
      _report(error);
      return;
    }
    if (!mounted || read != _reads || !_idle) return;
    if (sent != _views.sent(block)) return;
    if (stored.isEmpty) return;
    seen.shows(announced);
    if (_draft.held) {
      if ((announced ?? 0) + 1 == _draft.version) return;
      _detach();
      _draft = _newDraft();
    }
    _draft
      ..base = sectionText(stored)
      ..version = (announced ?? 0) + 1;
    final before = model.field.text;
    model.onSplice = null;
    model.load(stored);
    model.onSplice = _splice;
    _moveFormulas(before);
    _swap();
    unawaited(_computeValues(block, stored));
    if (!_loaded) {
      setState(() => _loaded = true);
      _views.outline.discover();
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
    _pause?.cancel();
    _draft.send(edits);
    if (_slash != null) _offer();
  }

  void _then(SectionStep write) {
    model.endComposition();
    _pause?.cancel();
    _draft.step(write, '\n${model.field.text}');
  }

  @override
  Rect? caretRect() => editor?.caretRect();

  Future<void> settled() async {
    while (_draft.writing != null) {
      await _draft.writing;
    }
  }

  void _takeCaret() {
    updateKeepAlive();
    if (!_loaded) return;
    final editor = this.editor;
    if (editor == null) return;
    final caret = _views.caret.value;
    if (caret != null) {
      if (caret.view != _view || caret.kind != .section) {
        _wanted = null;
        return;
      }
      _views.caret.value = null;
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
      if (_loadingClick case final point?) {
        _loadingClick = null;
        editor?.placeAt(point);
      }
    });
  }

  void _moved() {
    if (_expression != null) _formulaAt();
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
    final neighbour = _views.caretFrom(widget.index + by, by);
    if (neighbour == null) return;
    _views.moveCaret(
      Caret(neighbour.id, by < 0 ? caretEnd : 0, kind: neighbour.kind),
    );
  }

  bool _adjacent(int by) => _view != null && _views.adjacent(widget.index, by);

  bool _joinAbove() {
    if (widget.index == 0 || _view == null) return false;
    final above = _views.peek(widget.index - 1);
    if (above == null || above.kind != .section) return false;
    final draft = _draft;
    final index = widget.index;
    _then((_, _, _) async {
      await draft.join(above, index);
      final at = model.field.selection.extentOffset;
      _views.seekTo(Caret(above.id, draft.prefix + (at < 0 ? 0 : at)));
    });
    return true;
  }

  void _break(int para) {
    final at = model.marker(para);
    model.cut(para);
    final id = newId();
    final window = widget.index + 1;
    _views.seekTo(Caret(id, 0), window: window);
    _then((block, view, version) async {
      await _views.write(
        mutation(
          .breakSection,
          page: _page,
          view: view,
          version: version,
          at: at,
          id: id,
        ),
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
    _then((block, view, version) async {
      final views = _views;
      final applied = await views.write(
        mutation(
          kind == .code ? .turnIntoCode : .turnIntoMath,
          page: _page,
          view: view,
          version: version,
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

  void _insert(
    int para,
    Future<void> Function(BlockInsertion place) add, {
    bool template = false,
  }) {
    final at = model.marker(para);
    final last = para == model.paras.length - 1;
    final blankOnly = _blankLine;
    model.cut(para);
    final index = widget.index;
    _then((block, view, version) async {
      final views = _views;
      final stays = index >= (views.count ?? 0) - 1;
      String? after = view;
      if (at == 0) {
        after = index == 0 ? null : (await views.viewAt(index - 1))?.id;
      }
      final broken = blankOnly
          ? null
          : await views.write(
              mutation(
                .breakSection,
                page: _page,
                view: view,
                version: version,
                at: at,
              ),
              [block],
            );
      final left = at > 0 ? broken?.view : view;
      String? replace() {
        if (!last || stays || left == null) return null;
        final section = at > 0 ? views.keyFor(left).currentState : this;
        return section is SectionBlockState && !section._canReplace
            ? null
            : left;
      }

      await add(BlockInsertion(views, after, replace));
      if (!template || replace() == null) return;
      if (at > 0) {
        final answer = await _state.read(
          query(.section, page: _page, block: broken?.block),
        );
        final lines = answer.section;
        if (lines.length != 1 ||
            lines.single.style != .paragraph ||
            lines.single.runs.any((run) => run.text.isNotEmpty)) {
          return;
        }
      }
      await views.write(
        mutation(.removeView, page: _page, view: left),
        const [],
      );
    });
  }

  bool get _canReplace =>
      mounted &&
      _blankLine &&
      !model.holding &&
      !model.field.value.composing.isValid;

  bool get _blankLine => switch (model.paras) {
    [final only] => only.style == .paragraph && only.text.isEmpty,
    _ => false,
  };

  void _redraw() => setState(() {});

  void _edited() => _views.blockRange.value = null;

  void _extend(int by) {
    final views = _views;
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
    final views = _views;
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
    final views = _views;
    final keys = HardwareKeyboard.instance;
    final key = event.logicalKey;
    final view = _view;
    if (view == null ||
        !views.inRange(view) ||
        !keys.isShiftPressed && (key == .arrowLeft || key == .arrowRight)) {
      views.blockRange.value = null;
      return null;
    }
    final handled = KeyEventResult.handled;
    if (key == .backspace || key == .delete) {
      _state.track(views.deleteRange());
      return handled;
    }
    if (key == .escape) {
      views.blockRange.value = null;
      final editor = this.editor;
      if (editor != null) editor.select(editor.caret);
      return handled;
    }
    if ((keys.isMetaPressed || keys.isControlPressed) && key == .keyC) {
      _state.track(views.copyRange());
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

  void _offer() {
    final para = _slash;
    if (para == null) return;
    final text = para < model.paras.length ? model.paras[para].text : '';
    if (!text.startsWith('/') || editor?.caret.para != para) {
      return _closeMenu();
    }
    final choices = slashCommandsFor(
      text.substring(1),
      templates: [
        for (final template in _state.templates.usableIn(
          _state.templates.holdingPage(_page),
        ))
          if (template.id != _page) template,
      ],
      blank: _onFirstLine && (_views.count ?? 0) <= 1,
    );
    if (choices.isEmpty) {
      if (_menu.isShowing) _menu.hide();
      return;
    }
    if (!_menu.isShowing) _menu.show();
    setState(() {
      _choices = choices;
      _chosen = _chosen.clamp(0, choices.length - 1);
    });
  }

  void _openMenu(int para) {
    _slash = para;
    _chosen = 0;
    _offer();
  }

  void _closeMenu() {
    _expression = null;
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
    final views = _views;
    if (choice.template case final template?) {
      return _insert(
        para,
        (place) => views.insertTemplate(template, place.after),
        template: true,
      );
    }
    switch (choice.block) {
      case .code || .math:
        return _turnInto(para, choice.block!);
      case .media:
        final picked = await _pickFiles();
        if (picked.isEmpty || !mounted) return;
        return _insert(para, (place) => addMedia(place, picked));
      case .whiteboard || .conversation:
        final added = newId();
        views.focusBlock.value = added;
        return _insert(
          para,
          (place) => place.add(addedBlocks[choice.block]!, id: added),
        );
      case .embed:
        final link = await pickLink(context, embed: true);
        if (link == null || !mounted) return;
        return _insert(para, (place) => place.add(.addEmbed, link: link));
      case .chart || .calculation:
        return _insert(para, (place) => place.add(addedBlocks[choice.block]!));
      case .app:
        final app = await pickApp(context, _state, page: _page);
        if (app == null || !mounted) return;
        return _insert(para, (place) => place.add(.addAppView, app: app));
      default:
    }
    TableChoice? picked;
    if (choice.block == .database) {
      picked = await pickTable(context, _state, choice.layout, page: _page);
      if (picked == null || !mounted) return;
    }
    final id = newId();
    final window = widget.index + 1;
    _insert(para, (place) async {
      final added = await place.add(
        .addDatabaseBlock,
        picked: picked,
        layout: choice.layout,
        id: id,
      );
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
    _insert(_emptyAt(run.para), (place) => place.add(.addEmbed, link: link));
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
    if (!_views.ready.value) return .handled;
    if (isPaste(event)) {
      _state.track(_paste());
      return .handled;
    }
    if (_views.blockRange.value != null) {
      final handled = _rangeKey(event);
      if (handled != null) return handled;
    }
    if (_expression != null) {
      final key = event.logicalKey;
      if (key == .enter || key == .numpadEnter) {
        return _submit() ? .handled : .ignored;
      }
      if (key == .tab && _suggestions.isNotEmpty) {
        _takeName(_chosen < 0 ? 0 : _chosen);
        return .handled;
      }
      return _picker.key(event);
    }
    if (_rows.currentState?.key(event) == .handled) {
      return .handled;
    }
    return _menu.isShowing ? _picker.key(event) : .ignored;
  }

  Future<void> _paste() async {
    final paste = _views.pendingPaste = _applyPaste(_views.pendingPaste)
        .whenComplete(settled);
    try {
      await paste;
    } finally {
      if (_views.pendingPaste == paste) _views.pendingPaste = null;
    }
  }

  Future<PastePoint?> _applyPaste(Future<PastePoint?>? previous) async {
    const retry = 'Paste again: the first paste was still being inserted.';
    final views = _views;
    final editor = this.editor;
    if (editor == null) return null;
    final inputs = _state.pendingPlacementsDropped.value;
    final read = Future.sync(readClipboard).timeout(const Duration(seconds: 4))
      ..ignore();
    final at = previous == null
        ? (editor, model.field.value, inputs)
        : await previous;
    bool current() {
      final valid =
          mounted &&
          !views.closed &&
          this.editor == editor &&
          at == (editor, model.field.value, inputs) &&
          (previous == null ||
              _focus.hasFocus &&
                  inputs == _state.pendingPlacementsDropped.value);
      if (!valid && previous != null) _state.report(retry);
      return valid;
    }

    if (!current()) return null;
    final Pasted pasted;
    try {
      pasted = await read;
    } on Object catch (error) {
      _state.report(
        previous == null
            ? 'Liquid could not read the clipboard: $error'
            : retry,
      );
      return null;
    }
    final copy = SectionMarkdown.checked(pasted);
    final table = copy != null || pasted.text == null && pasted.html == null
        ? null
        : await cellsForTable(clipboard: cellsOf(pasted));
    if (pasted.skippedNotice case final told?) _state.report(told);
    if (!current()) return null;
    if (pasted.files.isNotEmpty || pasted.image != null) {
      final image = pasted.image;
      final sources = image != null
          ? [MediaSource.bytes('Pasted image.png', image)]
          : await sourcesAt(_state, pasted.files);
      if (sources.isEmpty || !current()) return null;
      _insert(_emptyAt(editor.caret.para), (place) => addMedia(place, sources));
      return null;
    }
    if (pasted.code case final code?) {
      _turnInto(
        _emptyAt(editor.caret.para),
        .code,
        code: code,
        language: pasted.language,
      );
      return null;
    }
    final text = pasted.text;
    if (_state.copiedView case final copied?
        when copied.copy == pasted.pageCopy) {
      await settled();
      if (!current()) return null;
      if (await views.pasteCopy(copied, _view)) return null;
      if (!current()) return null;
      _state.copiedView = null;
    }
    if (_state.copiedBlock case final copied?
        when copied.copy == pasted.pageCopy) {
      await settled();
      if (!current()) return null;
      if (await views.pasteBlock(copied, _view)) return null;
      if (!current()) return null;
      _state.copiedBlock = null;
    }
    if (table != null && mounted) {
      final region = regionIn(context);
      _insert(
        _emptyAt(editor.caret.para),
        (place) => pasteTable(place, table, region, text: text),
      );
      return null;
    }
    if (text == null || text.isEmpty || !current()) return null;
    final plain = text.replaceAll('\r\n', '\n');
    final own = copy?.own;
    final web =
        own == null && pasted.cells == null && pastedAddress(plain) == null
        ? pageMarkdown(pasted.html, plain: plain)
        : null;
    var markdown = own ?? web ?? plain;
    var encoded = own != null || web != null;
    var items = SectionMarkdown.read(markdown, encoded);
    if (web != null &&
        (!items.every(_webItem) || !_sameWebText(items, plain))) {
      markdown = plain;
      encoded = false;
      items = SectionMarkdown.read(plain, false);
    }
    if (items case [final only] when only.kind != .paragraph) {
      _turnInto(
        _emptyAt(editor.caret.para),
        only.kind == .code ? .code : .math,
        code: only.text,
        language: only.language,
      );
      return null;
    }
    if (items.length > 1 && items.any((item) => item.kind != .paragraph)) {
      _pasteBlocks(editor, markdown, items, encoded);
      return null;
    }
    final page = liquidReference(text.trim())?.page;
    editor.paste(
      text,
      parsed: items,
      copy: copy,
      linkTitle:
          pasted.linkTitle ??
          (page == null
              ? null
              : switch (_state.titleOf(page)) {
                  '' => untitled,
                  final title => title,
                }),
    );
    return (editor, model.field.value, inputs);
  }

  static bool _sameWebText(List<BridgePasted> items, String plain) {
    return sameWebText(
      items.map(
        (item) => (
          text: item.kind == .paragraph
              ? item.paragraph.runs.map((run) => run.text).join()
              : item.text,
          list: listed(item.paragraph.style),
          quote: item.paragraph.style == .quote,
        ),
      ),
      plain,
    );
  }

  static bool _webItem(BridgePasted item) {
    for (final run in item.paragraph.runs) {
      for (final mark in run.marks) {
        if (mark.kind == .mention || mark.kind == .value) return false;
        if (mark.kind == .link) {
          final url = pastedAddress(mark.url ?? '');
          if (url == null || url.startsWith('liquid:')) return false;
        }
      }
    }
    return true;
  }

  void _pasteBlocks(
    SectionEditorState editor,
    String text,
    List<BridgePasted> items,
    bool encoded,
  ) {
    final (a, b) = editor.ordered;
    final at = model.flat(a);
    final delete = model.flat(b) - at;
    final kind = switch (items.last.kind) {
      .code => BridgeBlockKind.code,
      .math => BridgeBlockKind.math,
      _ => BridgeBlockKind.section,
    };
    final inputs = _state.pendingPlacementsDropped.value;
    var last = widget.index;
    for (final (index, item) in items.indexed) {
      if (item.kind != .paragraph ||
          index > 0 && items[index - 1].kind != .paragraph) {
        last++;
      }
    }
    _then((block, view, version) async {
      final applied = await _views.write(
        mutation(
          .pasteMarkdown,
          page: _page,
          view: view,
          version: version,
          at: at,
          delete: delete,
          text: text,
          on: encoded,
        ),
        [block],
      );
      if (inputs != _state.pendingPlacementsDropped.value) return;
      _views.seekTo(
        Caret(applied.view!, applied.at!, kind: kind),
        window: last,
      );
    });
  }

  TextRange? _expression;
  late Future<List<Suggestion>> _names;
  List<Suggestion> _suggestions = const [];
  String? _issue;

  bool _formulaAt([int start = 0, String inserted = '']) {
    final field = model.field;
    if (inserted == '\n') return _submit();
    final fresh = _expression?.isCollapsed ?? true;
    final at = fresh ? start : _expression!.start;
    final end = fresh ? field.selection.end : _expression!.end;
    if (fresh && !inserted.startsWith('=') ||
        end <= at ||
        field.selection.start < at ||
        field.selection.end > end ||
        field.text.substring(at, end).contains('\n') ||
        !field.text.startsWith('=', at) ||
        end > at + 1 && RegExp(r'[\s=>]').hasMatch(field.text[at + 1])) {
      if (_expression != null) _closeMenu();
      return false;
    }
    if (fresh) {
      final left = start > 0 ? field.text[start - 1] : '';
      if (left != chipMark && left.trim().isNotEmpty) return false;
      final pos = model.at(start);
      final marks = model.paras[pos.para].marksAt(pos.offset);
      if (marks.keys.any((k) => k == .code || k == .link)) return false;
      _rows.currentState?.close();
      _names = sectionNames(_state, _page);
    }
    final range = _expression = TextRange(start: at, end: end);
    _suggestions = const [];
    _issue = null;
    _chosen = -1;
    if (_menu.isShowing) _menu.hide();
    unawaited(_suggest(range));
    return true;
  }

  late TextRange _word;

  Future<void> _suggest(TextRange range) async {
    try {
      final known = await _names;
      if (!mounted || !identical(_expression, range)) return;
      final field = model.field;
      if (!field.value.composing.isCollapsed) return;
      final source = range.textInside(field.text).substring(1);
      final caret = field.selection.extentOffset - range.start - 1;
      final words = RegExp(r"""(?:'[^']*'?|"[^"]*"?|[^'"(),;+−*/^&=<>%-])+""");
      for (final part in words.allMatches(source)) {
        if (part.start > caret || part.end < caret) continue;
        final word = part[0]!.trim();
        final start = range.start + 1 + source.indexOf(word, part.start);
        _word = TextRange(start: start, end: start + word.length);
        if (word.isNotEmpty) _suggestions = suggestionsFor(word, known);
        break;
      }
      final lower = source.toLowerCase();
      final used = known.where((s) => lower.contains(s.lower));
      _issue = resolveNames(source, used).$2;
    } on Object catch (error) {
      if (!mounted || !identical(_expression, range)) return;
      _issue = messageOf(error);
    }
    if (_issue != null || _suggestions.isNotEmpty) {
      _redraw();
      _menu.show();
    }
  }

  bool _submit() {
    final range = _expression;
    if (range == null || range.end <= range.start + 1) {
      _closeMenu();
      return false;
    }
    if (_chosen >= 0) {
      _takeName(_chosen);
      return true;
    }
    final text = range.textInside(model.field.text);
    final item = SubmittedFormula(range.end, text);
    _state.submissions[item] = _draft;
    _closeMenu();
    _suggestions = const [];
    editor?.select(model.at(range.end));
    _expression = TextRange.collapsed(range.start);
    unawaited(_resolve(item));
    return true;
  }

  void _splice(int start, int end, int length) {
    final delta = start + length - end;
    _state.submissions.removeWhere((item, draft) {
      if (draft != _draft || start >= item.end) return false;
      if (end > item.start) return true;
      item.end += delta;
      return false;
    });
    final range = _expression;
    if (range == null || range.isCollapsed || start > range.end) return;
    final before = start < range.start;
    if (end > (before ? range.start : range.end)) return _closeMenu();
    final at = before ? range.start + delta : range.start;
    _expression = TextRange(start: at, end: range.end + delta);
  }

  void _moveFormulas(String before) {
    final text = model.field.text;
    if (text == before) return;
    late final moves = TextMoves(before, text);
    _state.submissions.removeWhere((item, draft) {
      if (draft != _draft) return false;
      final start = moves.placed(item.start + 1) - 1;
      if (start < 0) return true;
      item.end = moves.placed(item.end);
      return start != item.start || !text.startsWith(item.text, start);
    });
    final range = _expression;
    if (range == null || range.isCollapsed) return;
    final end = moves.placed(range.end);
    final start = end - (range.end - range.start);
    if (start < 0 || !text.startsWith(range.textInside(before), start)) {
      _closeMenu();
    } else if (end != range.end) {
      _expression = TextRange(start: start, end: end);
      _formulaAt();
    }
  }

  Future<void> _resolve(SubmittedFormula item) async {
    final pending = _expression;
    final source = item.text.substring(1);
    final queue = _state.submissions;
    try {
      final (formula, issue) = resolveNames(source, await _names, check: true);
      if (issue != null) throw issue;
      if (formula.contains('{') && queue.containsKey(item)) {
        final fresh = await sectionNames(_state, _page);
        final (current, problem) = resolveNames(source, fresh);
        if (problem != null) throw problem;
        if (current != formula) throw 'A reference changed.';
      }
      item.value = BridgeMark(kind: .value, formula: formula, shown: item.text);
    } on Object catch (error) {
      if (queue.remove(item) == null) return;
      if (identical(_expression, pending)) {
        setState(() => _issue = messageOf(error));
        _menu.show();
      } else {
        _state.report(messageOf(error));
      }
    }
    if (mounted) _swap();
  }

  void _swap() async {
    final queue = _state.submissions;
    if (queue.isEmpty || !_idle || model.holding || _draft.held) return;
    final item = queue.keys.where((k) => queue[k] == _draft).firstOrNull;
    if (item == null || item.value == null || _draft.version == 0) return;
    if (_state.input ?? _state.pageWork(_page) case final saving?) {
      await saving;
      if (mounted) _swap();
      return;
    }
    if (_draft.base != '\n${model.field.text}') return;
    queue.remove(item);
    final range = TextRange(start: item.start, end: item.end);
    model.correct(range, chipMark, item.value);
    if (_expression?.isCollapsed == false) _formulaAt();
  }

  void _takeName(int index) {
    final Suggestion(:name, :reference) = _suggestions[index];
    final function = reference == null;
    final reuse =
        function &&
        _word.end < _expression!.end &&
        model.field.text.startsWith('(', _word.end);
    editor?.typeText(
      function ? '$name(' : name,
      reuse ? TextRange(start: _word.start, end: _word.end + 1) : _word,
    );
  }

  Picker get _picker => Picker(
    width: 280,
    count: _expression == null ? _choices.length : _suggestions.length,
    chosen: _chosen < 0 ? null : _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: _expression == null ? (i) => _take(_choices[i]) : _takeName,
    onEscape: _closeMenu,
  );

  Object? _formulaOpening;

  void _forgetPending() {
    _loadingTap?.dispose();
    _loadingTap = null;
    _loadingClick = null;
    _formulaOpening = null;
    _valueAt = null;
  }

  void _editFormula(ValueRun run, Rect rect) async {
    final opening = _formulaOpening = Object();
    _formulaRefs ??= await loadFormulaReferences(_state, page: _page);
    if (!mounted || _formulaOpening != opening) return;
    _formulaOpening = null;
    setState(() => _formulaShown = (run, rect));
    _formulaCard.show();
  }

  void _commitFormula(ValueRun run, String formula) {
    final at = (para: run.para, offset: run.start);
    final start = model.flat(at);
    model.write([
      edit(.splice, at: start, end: start + run.end - run.start),
      if (formula.isNotEmpty) edit(.value, at: start, text: formula),
    ]);
    if (formula.isNotEmpty) _valueAt = at;
  }

  Widget _card(BuildContext context) {
    final (run, rect) = _formulaShown;
    final ws = context.ws;
    final known = _formulaRefs!;
    final names = {
      for (final item in known.names) item.reference!.token: item.name,
    };
    final formula = run.formula;
    return Positioned(
      left: rect.left,
      top: rect.bottom + 4,
      child: Container(
        width: 320,
        padding: const .all(WsMetrics.space2),
        decoration: roundedBox(ws.card, border: ws.border),
        child: FormulaField(
          finishing: _state.finishing,
          key: ValueKey('section formula ${run.para} ${run.start}'),
          formula: formula,
          names: tokenNames(formula, (ids, _) => names['{${ids.join('.')}}']),
          known: () => [...known.names, ...formulaFunctions],
          linked: (token) => known.links[token],
          onCommit: (text, _) async => _commitFormula(run, text),
          onBack: () {
            _formulaCard.hide();
            _focus.requestFocus();
          },
          onDone: _formulaCard.hide,
          always: true,
        ),
      ),
    );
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
      if (SemanticsBinding.instance.semanticsEnabled) {
        announce(context, style == .done ? 'Unchecked' : 'Checked');
      }
    }
  }

  void _press(PointerDownEvent event) {
    final tap = TapGestureRecognizer()
      ..onTapUp = (up) {
        final active = editor;
        if (active == null) {
          _loadingClick = up.globalPosition;
        } else {
          active.placeAt(up.globalPosition);
        }
      }
      ..addPointer(event);
    scheduleMicrotask(() {
      if (!mounted) return tap.dispose();
      _loadingTap?.dispose();
      _loadingTap = tap;
    });
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    if (!_loaded) {
      return Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: _press,
        child: const SizedBox(
          width: double.infinity,
          height: WsMetrics.lhProse,
        ),
      );
    }
    Widget editor = SectionEditor(
      key: _editor,
      workspace: _state,
      comments: _views.comments,
      view: () => _view,
      model: model,
      pageIndex: widget.index,
      focusNode: _focus,
      placeholder: widget.placeholder,
      onMove: _moved,
      onLeave: _leave,
      onAdjacent: _adjacent,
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
      overlayChildBuilder: _card,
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
      onClose: _expression == null ? null : _closeMenu,
      width: 300,
      height: _expression == null
          ? SlashCommands.heightFor(_choices)
          : WsMetrics.rowMenu * (_suggestions.length + 1) +
                2 * WsMetrics.space1,
      gap: 0,
      menu: (context) => _expression != null
          ? formulaMenu(_picker, _suggestions, _issue, reset: _expression)
          : SlashCommands(
              choices: _choices,
              chosen: _chosen,
              onChoose: _take,
              onHover: (index) => setState(() => _chosen = index),
            ),
      child: Padding(
        padding: const .only(bottom: WsMetrics.space1),
        child: TapRegion(groupId: _menu, child: editor),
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
