import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import '../../rust/api/markdown.dart';
import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';
import '../../menu.dart';
import '../../theme/tokens.g.dart';
import '../focus_gate.dart';
import '../paste.dart' show writeClipboard;
import '../text_edit.dart' show rebased;
import '../workspace_state.dart' show requestIsCurrent;
import 'section_links.dart';
import 'section_model.dart';
import 'section_paragraph.dart';

const delimiters = {
  BridgeMarkKind.bold: '**',
  BridgeMarkKind.italic: '*',
  BridgeMarkKind.strike: '~~',
  BridgeMarkKind.code: '`',
};

const shortcuts = {
  '# ': BridgeTextStyle.heading1,
  '## ': BridgeTextStyle.heading2,
  '### ': BridgeTextStyle.heading3,
  '- ': BridgeTextStyle.bullet,
  '* ': BridgeTextStyle.bullet,
  '1. ': BridgeTextStyle.numbered,
  '[] ': BridgeTextStyle.todo,
  '" ': BridgeTextStyle.quote,
  '> ': BridgeTextStyle.toggle,
};

const sectionBreak = '---';
const codeShortcut = '```';
const mathShortcut = r'$$';

typedef Selection = ({Pos base, Pos extent});
typedef Composing = ({int para, int at, String text});
typedef _Anchor = ({String from, int fromAt, String to, int toAt, String text});

abstract final class SectionMarkdown {
  static String Function(List<BridgeParagraph> paragraphs) write = (
    paragraphs,
  ) => markdownOf(paragraphs: paragraphs);

  static List<BridgePasted> Function(String text, bool ours) read = (
    text,
    ours,
  ) => pastedMarkdown(text: text, ours: ours);

  static String? copied;

  static List<BridgePasted> pasted(String text) => read(text, text == copied);
}

class SectionEditor extends StatefulWidget {
  const SectionEditor({
    super.key,
    required this.model,
    this.focusNode,
    this.onLeave,
    this.onJoinAbove,
    this.onBreak,
    this.onSlash,
    this.onTurnInto,
    this.onKey,
    this.onLink,
    this.onFormula,
    this.onValue,
    this.onReport,
    this.onExtend,
    this.onDragOut,
    this.onMove,
    this.placeholder,
    this.beginRequest,
  });

  final SectionModel model;
  final FocusNode? focusNode;
  final void Function()? onMove;
  final void Function(int by, double? x)? onLeave;
  final bool Function()? onJoinAbove;
  final void Function(int para)? onBreak;
  final void Function(int para)? onSlash;
  final void Function(int para, BridgeBlockKind kind)? onTurnInto;
  final KeyEventResult Function(KeyEvent event)? onKey;
  final void Function(String url)? onLink;
  final void Function(Pos at, Rect rect)? onFormula;
  final void Function(ValueRun run, Rect rect)? onValue;
  final void Function(String problem)? onReport;
  final void Function(int by)? onExtend;
  final bool Function(Offset global)? onDragOut;
  final String? placeholder;
  final Object Function()? beginRequest;

  @override
  State<SectionEditor> createState() => SectionEditorState();
}

class SectionEditorState extends State<SectionEditor>
    with TextInputClient
    implements DeltaTextInputClient {
  SectionModel get model => widget.model;
  late final FocusNode focus = widget.focusNode ?? FocusNode();
  final selection = ValueNotifier<Selection>((
    base: (para: 0, offset: 0),
    extent: (para: 0, offset: 0),
  ));
  final inside = ValueNotifier(true);
  final repaint = ValueNotifier(0);
  Map<BridgeMarkKind, BridgeMark>? pending;
  Composing? composing;
  final views = <int, ParagraphViewState>{};
  TextInputConnection? _connection;
  TextEditingValue _ime = TextEditingValue.empty;
  double? _goalX;
  final hovered = ValueNotifier<(LinkRun, Rect)?>(null);
  final _card = OverlayPortalController();
  Timer? _unhover;
  (Offset, LinkRun?)? _press;
  ValueRun? _pressedValue;
  static const _margin = 600.0;
  ScrollPosition? _scrolled;
  Set<int>? _window;
  var _built = <int>{};

  Pos get caret => selection.value.extent;
  bool get collapsed =>
      compare(selection.value.base, selection.value.extent) == 0;
  (Pos, Pos) get ordered {
    final s = selection.value;
    return compare(s.base, s.extent) <= 0
        ? (s.base, s.extent)
        : (s.extent, s.base);
  }

  @override
  void initState() {
    super.initState();
    focus.addListener(_onFocus);
    model.addListener(_onModel);
    WidgetsBinding.instance.addPostFrameCallback((_) => _update());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final position = Scrollable.maybeOf(context)?.position;
    if (position == _scrolled) return;
    _scrolled?.removeListener(_update);
    _scrolled = position;
    position?.addListener(_update);
    _window ??= {for (var index = 0; index < 40; index++) index};
  }

  @override
  void didUpdateWidget(SectionEditor oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.model != model) {
      oldWidget.model.removeListener(_onModel);
      model.addListener(_onModel);
      _onModel();
    }
  }

  @override
  void dispose() {
    _scrolled?.removeListener(_update);
    model.removeListener(_onModel);
    focus.removeListener(_onFocus);
    _connection?.close();
    _unhover?.cancel();
    hovered.dispose();
    if (widget.focusNode == null) focus.dispose();
    super.dispose();
  }

  void _onModel() {
    Pos clamp(Pos at) {
      final para = at.para.clamp(0, model.paras.length - 1);
      return (
        para: para,
        offset: at.offset.clamp(0, model.paras[para].text.length),
      );
    }

    final s = selection.value;
    final base = clamp(s.base);
    final extent = clamp(s.extent);
    if (base != s.base || extent != s.extent) {
      selection.value = (base: base, extent: extent);
    }
    _rebaseComposing();
    setState(() {});
    WidgetsBinding.instance.addPostFrameCallback((_) => _update());
  }

  double _estimate(Para para) {
    final (_, line, _, top) = paragraphMetrics(para.style);
    final lines = math.max(1, (para.text.length / 60).ceil());
    return top + line * lines + WsMetrics.space1;
  }

  Set<int>? _visible() {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.attached) return null;
    final viewport = RenderAbstractViewport.maybeOf(box) as RenderBox?;
    if (viewport == null || !viewport.attached) return null;
    final top = box.localToGlobal(Offset.zero, ancestor: viewport).dy;
    final from = -top - _margin;
    final to = viewport.size.height - top + _margin;
    final shown = <int>{};
    var y = 0.0;
    for (var index = 0; index < model.paras.length && y <= to; index++) {
      final para = model.paras[index];
      final height = para.height ?? _estimate(para);
      if (y + height >= from) shown.add(index);
      y += height;
    }
    return shown;
  }

  void _update() {
    if (!mounted || _scrolled == null) return;
    final shown = _visible();
    if (shown == null || setEquals(shown, _window)) return;
    setState(() => _window = shown);
  }

  void _rebaseComposing() {
    final composed = composing;
    if (composed == null || composed.para >= model.paras.length) return;
    final text = model.paras[composed.para].text;
    final end = composed.at + composed.text.length;
    final before = _ime.text.replaceRange(composed.at, end, '');
    if (before == text) return;
    final at = rebased(composed.at, before, text);
    composing = (para: composed.para, at: at, text: composed.text);
    final shown = at + composed.text.length;
    _ime = TextEditingValue(
      text: text.replaceRange(at, at, composed.text),
      selection: TextSelection.collapsed(offset: shown),
      composing: TextRange(start: at, end: shown),
    );
    _connection?.setEditingState(_ime);
    _placeIme();
  }

  void _onFocus() {
    if (focus.hasFocus) {
      _connection ??= TextInput.attach(
        this,
        const TextInputConfiguration(
          enableDeltaModel: true,
          inputType: TextInputType.multiline,
          inputAction: TextInputAction.newline,
          enableSuggestions: false,
          autocorrect: false,
        ),
      );
      _connection!.show();
      _syncIme();
    } else {
      composing = null;
      _connection?.close();
      _connection = null;
    }
    repaint.value++;
  }

  Pos _snap(Pos at) {
    final para = at.para.clamp(0, model.paras.length - 1);
    final text = model.paras[para].text;
    final offset = at.offset.clamp(0, text.length);
    return offset > 0 &&
            offset < text.length &&
            _isLow(text.codeUnitAt(offset)) &&
            _isHigh(text.codeUnitAt(offset - 1))
        ? (para: para, offset: offset - 1)
        : (para: para, offset: offset);
  }

  void select(Pos base, [Pos? extent, bool keepGoal = false]) {
    widget.onMove?.call();
    selection.value = (base: _snap(base), extent: _snap(extent ?? base));
    pending = null;
    inside.value = true;
    if (!keepGoal) _goalX = null;
    if (!_built.contains(caret.para)) setState(() {});
    _syncIme();
  }

  void place(Pos at) => select(at);

  bool get _atEndEdge {
    final para = model.paras[caret.para];
    final offset = caret.offset;
    if (offset == 0) return false;
    final before = para.marksAt(offset - 1);
    final after = para.marksAt(offset);
    return before.keys.any(
      (kind) => growing.contains(kind) && !after.containsKey(kind),
    );
  }

  Map<BridgeMarkKind, BridgeMark> typingMarks() {
    if (pending != null) return pending!;
    final para = model.paras[caret.para];
    final offset = caret.offset;
    final before = offset > 0
        ? para.marksAt(offset - 1)
        : const <BridgeMarkKind, BridgeMark>{};
    final after = para.marksAt(offset);
    return {
      for (final entry in before.entries)
        if (entry.key != BridgeMarkKind.value &&
            (growing.contains(entry.key)
                ? (inside.value || after.containsKey(entry.key))
                : after[entry.key] == entry.value))
          entry.key: entry.value,
    };
  }

  void typeText(String text) {
    if (text == '=' &&
        collapsed &&
        widget.onFormula != null &&
        _startsWord(caret)) {
      return widget.onFormula!(_outside(caret), _caretRect(caret));
    }
    var at = caret;
    final marks = typingMarks();
    if (!collapsed) {
      final (a, b) = ordered;
      at = model.delete(a, b);
    }
    at = _outside(at);
    model.insert(at, text, marks);
    select((para: at.para, offset: at.offset + text.length));
    _shortcut();
  }

  bool _startsWord(Pos at) =>
      at.offset == 0 || model.paras[at.para].text[at.offset - 1].trim().isEmpty;

  void _shortcut() {
    final c = caret;
    final para = model.paras[c.para];
    final before = para.text.substring(0, c.offset);
    if (para.style == BridgeTextStyle.paragraph && c.offset == before.length) {
      final style = shortcuts[before];
      if (style != null) {
        model.delete((para: c.para, offset: 0), c);
        model.restyle(c.para, style);
        select((para: c.para, offset: 0));
        return;
      }
    }
    if (before == '/' && para.text == '/' && widget.onSlash != null) {
      widget.onSlash!(c.para);
      return;
    }
    final turn = widget.onTurnInto;
    if (turn != null && para.style == BridgeTextStyle.paragraph) {
      final kind = before == codeShortcut
          ? BridgeBlockKind.code
          : before == mathShortcut && para.text == mathShortcut
          ? BridgeBlockKind.math
          : null;
      if (kind != null) {
        model.delete((para: c.para, offset: 0), c);
        select((para: c.para, offset: 0));
        return turn(c.para, kind);
      }
    }
    for (final MapEntry(key: kind, value: mark) in delimiters.entries) {
      if (!before.endsWith(mark)) continue;
      final open = before.lastIndexOf(mark, before.length - mark.length - 1);
      if (open < 0) continue;
      final inner = before.substring(
        open + mark.length,
        before.length - mark.length,
      );
      if (inner.isEmpty || inner.trim() != inner) continue;
      if (kind == BridgeMarkKind.italic &&
          (before.endsWith('**') || (open > 0 && before[open - 1] == '*'))) {
        continue;
      }
      final line = c.para;
      model.delete((para: line, offset: before.length - mark.length), c);
      model.delete(
        (para: line, offset: open),
        (para: line, offset: open + mark.length),
      );
      final start = (para: line, offset: open);
      final end = (para: line, offset: open + inner.length);
      model.mark(start, end, BridgeMark(kind: kind), on: true);
      select(end);
      inside.value = false;
      return;
    }
  }

  void enter({bool soft = false}) {
    if (soft) return typeText('\n');
    var at = caret;
    if (!collapsed) {
      final (a, b) = ordered;
      at = model.delete(a, b);
    }
    final para = model.paras[at.para];
    if (para.text == sectionBreak && at.para > 0 && widget.onBreak != null) {
      return widget.onBreak!(at.para);
    }
    if (para.text.isEmpty && para.style != BridgeTextStyle.paragraph) {
      model.restyle(at.para, BridgeTextStyle.paragraph);
      return select(at);
    }
    select(model.split(at));
  }

  void backspace() {
    if (!collapsed) {
      final (a, b) = ordered;
      return select(model.delete(a, b));
    }
    final c = caret;
    final para = model.paras[c.para];
    if (c.offset > 0) {
      final value = model.valueAt((para: c.para, offset: c.offset - 1));
      if (value != null) {
        return select(
          model.delete(
            (para: value.para, offset: value.start),
            (para: value.para, offset: value.end),
          ),
        );
      }
      final from = _previous(para.text, c.offset);
      return select(model.delete((para: c.para, offset: from), c));
    }
    if (c.para == 0 && (widget.onJoinAbove?.call() ?? false)) return;
    if (para.style != BridgeTextStyle.paragraph) {
      model.restyle(c.para, BridgeTextStyle.paragraph);
      return select(c);
    }
    if (c.para == 0) return;
    select(model.delete(model.end(c.para - 1), c));
  }

  void deleteForward() {
    if (!collapsed) return backspace();
    final c = caret;
    final para = model.paras[c.para];
    if (c.offset < para.text.length) {
      final value = model.valueAt(c);
      if (value != null) {
        return select(
          model.delete(
            (para: value.para, offset: value.start),
            (para: value.para, offset: value.end),
          ),
        );
      }
      select(
        model.delete(c, (para: c.para, offset: _next(para.text, c.offset))),
      );
    } else if (c.para + 1 < model.paras.length) {
      select(model.delete(c, (para: c.para + 1, offset: 0)));
    }
  }

  void toggle(BridgeMarkKind kind) {
    if (collapsed) {
      final marks = Map.of(typingMarks());
      if (marks.remove(kind) == null) marks[kind] = BridgeMark(kind: kind);
      pending = marks;
      repaint.value++;
      return;
    }
    final (a, b) = ordered;
    model.mark(a, b, BridgeMark(kind: kind), on: !model.covered(a, b, kind));
  }

  void clearMarks() {
    if (collapsed) {
      pending = {};
      repaint.value++;
      return;
    }
    final (a, b) = ordered;
    model.clear(a, b);
  }

  List<BridgeParagraph> get selectedParagraphs {
    final (a, b) = ordered;
    return [
      for (var i = a.para; i <= b.para; i++)
        model.paras[i].slice(
          i == a.para ? a.offset : 0,
          i == b.para ? b.offset : model.paras[i].text.length,
        ),
    ];
  }

  LinkRun? linkAt(Pos at) {
    final para = model.paras[at.para];
    if (at.offset < 0 || at.offset >= para.text.length) return null;
    final url = para.marksAt(at.offset)[BridgeMarkKind.link]?.url;
    if (url == null) return null;
    bool same(int offset) =>
        para.marksAt(offset)[BridgeMarkKind.link]?.url == url;
    var start = at.offset;
    while (start > 0 && same(start - 1)) {
      start--;
    }
    var end = at.offset + 1;
    while (end < para.text.length && same(end)) {
      end++;
    }
    return (para: at.para, start: start, end: end, url: url);
  }

  void pasteLink(String url, {String? title}) {
    final mark = BridgeMark(kind: BridgeMarkKind.link, url: url);
    if (!collapsed) {
      final (a, b) = ordered;
      model.mark(a, b, mark, on: true);
      return select(b);
    }
    final text = title == null || title.trim().isEmpty
        ? linkHost(url)
        : title.trim().replaceAll('\n', ' ');
    final at = caret;
    model.insert(at, text, {...typingMarks(), BridgeMarkKind.link: mark});
    select((para: at.para, offset: at.offset + text.length));
  }

  void setLink(LinkRun run, LinkChoice choice) {
    final a = (para: run.para, offset: run.start);
    final b = (para: run.para, offset: run.end);
    final old = BridgeMark(kind: BridgeMarkKind.link, url: run.url);
    if (choice.url.isEmpty) return model.mark(a, b, old, on: false);
    final mark = BridgeMark(kind: BridgeMarkKind.link, url: choice.url);
    final para = model.paras[run.para];
    final title = choice.title.replaceAll('\n', ' ');
    if (title.isEmpty || title == para.text.substring(run.start, run.end)) {
      return model.mark(a, b, mark, on: true);
    }
    final marks = {...para.marksAt(run.start), BridgeMarkKind.link: mark};
    model.delete(a, b);
    model.insert(a, title, marks);
    select((para: run.para, offset: run.start + title.length));
  }

  _Anchor _anchor(Pos a, Pos b) => (
    from: model.paras[a.para].id,
    fromAt: a.offset,
    to: model.paras[b.para].id,
    toAt: b.offset,
    text: _between(a, b),
  );

  String _between(Pos a, Pos b) => a.para == b.para
      ? model.paras[a.para].text.substring(a.offset, b.offset)
      : [
          model.paras[a.para].text.substring(a.offset),
          for (var i = a.para + 1; i < b.para; i++) model.paras[i].text,
          model.paras[b.para].text.substring(0, b.offset),
        ].join('\n');

  (Pos, Pos)? _resolve(_Anchor anchor) {
    final from = model.paras.indexWhere((para) => para.id == anchor.from);
    final to = model.paras.indexWhere((para) => para.id == anchor.to);
    if (from < 0 || to < 0) return null;
    final a = (para: from, offset: anchor.fromAt);
    final b = (para: to, offset: anchor.toAt);
    if (compare(a, b) > 0 ||
        a.offset > model.paras[from].text.length ||
        b.offset > model.paras[to].text.length) {
      return null;
    }
    return _between(a, b) == anchor.text ? (a, b) : null;
  }

  Future<void> editLink([LinkRun? run]) async {
    final request = widget.beginRequest?.call();
    hovered.value = null;
    run ??= collapsed
        ? linkAt(caret) ??
              (caret.offset > 0
                  ? linkAt((para: caret.para, offset: caret.offset - 1))
                  : null)
        : null;
    final para = run == null ? null : model.paras[run.para];
    final (a, b) = ordered;
    final _Anchor? kept = run != null
        ? _anchor(
            (para: run.para, offset: run.start),
            (para: run.para, offset: run.end),
          )
        : collapsed
        ? null
        : _anchor(a, b);
    final choice = await showLinkDialog(
      context,
      title: run == null ? null : para!.text.substring(run.start, run.end),
      url: run?.url ?? '',
      request: request,
      beginRequest: widget.beginRequest,
    );
    if (choice == null || !mounted) return;
    final span = kept == null ? null : _resolve(kept);
    if (kept != null && span == null) {
      return widget.onReport?.call(
        'The text changed while the dialog was open; the link was not set.',
      );
    }
    if (run != null && span != null) {
      setLink((
        para: span.$1.para,
        start: span.$1.offset,
        end: span.$2.offset,
        url: run.url,
      ), choice);
    } else if (choice.request == null || requestIsCurrent(choice.request)) {
      select(span?.$1 ?? a, span?.$2 ?? b);
      pasteLink(choice.url);
    }
    focusAfterWait(choice.request, focus);
  }

  void hoverLink(LinkRun run, Rect rect) {
    _unhover?.cancel();
    hovered.value = (run, rect);
    _card.show();
  }

  void leaveLink() {
    _unhover?.cancel();
    _unhover = Timer(const Duration(milliseconds: 300), () {
      if (mounted) hovered.value = null;
    });
  }

  Future<void> _menu(Offset at) async {
    final hit = this.hit(at);
    if (hit != null && collapsed) select(hit.$1);
    final selected = !collapsed;
    final run = linkAt(caret);
    const none = 'Select some text first';
    final chosen = await showContextMenu<VoidCallback>(
      context,
      at,
      (choose) => [
        MenuRow(
          label: 'Cut',
          detail: '⌘X',
          onTap: selected ? () => choose(() => _copy(cut: true)) : null,
          disabledReason: selected ? null : none,
        ),
        MenuRow(
          label: 'Copy',
          detail: '⌘C',
          onTap: selected ? () => choose(_copy) : null,
          disabledReason: selected ? null : none,
        ),
        MenuRow(label: 'Paste', detail: '⌘V', onTap: () => choose(_pastePlain)),
        const MenuDivider(),
        MenuRow(
          label: run != null ? 'Edit link…' : 'Add link…',
          detail: '⌘K',
          onTap: selected || run != null
              ? () => choose(() => editLink(run))
              : null,
          disabledReason: selected || run != null ? null : none,
        ),
        MenuRow(
          label: 'Clear formatting',
          detail: '⌘\\',
          onTap: selected ? () => choose(clearMarks) : null,
          disabledReason: selected ? null : none,
        ),
      ],
    );
    chosen?.call();
  }

  void paste(String text, {String? linkTitle}) {
    if (pastedAddress(text) case final url?) {
      return pasteLink(url, title: linkTitle);
    }
    final plain = text.replaceAll('\r\n', '\n');
    final style = model.paras[caret.para].style;
    pasteParagraphs(SectionMarkdown.pasted(plain));
    if (plain.endsWith('\n')) {
      select(model.split(caret));
      model.restyle(caret.para, style);
    }
  }

  void pasteParagraphs(List<BridgePasted> items) {
    if (!collapsed) {
      final (a, b) = ordered;
      select(model.delete(a, b));
    }
    final lines = <(BridgeTextStyle, int, List<BridgeRun>)>[
      for (final item in items)
        ...switch (item.kind) {
          BridgePastedKind.paragraph => [
            (item.paragraph.style, item.paragraph.indent, item.paragraph.runs),
          ],
          BridgePastedKind.table => [
            for (final row in item.text.split('\n'))
              (
                BridgeTextStyle.paragraph,
                0,
                [BridgeRun(text: row.replaceAll('\t', ' | '), marks: [])],
              ),
          ],
          BridgePastedKind.code => [
            for (final line in [
              '```${item.language}',
              ...item.text.split('\n'),
              '```',
            ])
              (
                BridgeTextStyle.paragraph,
                0,
                [BridgeRun(text: line, marks: [])],
              ),
          ],
          BridgePastedKind.math => [
            for (final line in [r'$$', ...item.text.split('\n'), r'$$'])
              (
                BridgeTextStyle.paragraph,
                0,
                [BridgeRun(text: line, marks: [])],
              ),
          ],
        },
    ];
    for (final (index, (style, indent, runs)) in lines.indexed) {
      if (index > 0) select(model.split(caret));
      if (index > 0 || caret.offset == 0) {
        model.restyle(caret.para, style);
        if (indent > 0) model.indentTo(caret.para, indent);
      }
      for (final run in runs) {
        if (run.text.isEmpty) continue;
        final at = caret;
        model.insert(at, run.text, {
          for (final mark in run.marks) mark.kind: mark,
        });
        select((para: at.para, offset: at.offset + run.text.length));
      }
    }
  }

  Future<void> _copy({bool cut = false}) async {
    if (collapsed) return;
    final markdown = SectionMarkdown.copied = SectionMarkdown.write(
      selectedParagraphs,
    );
    await writeClipboard(markdown);
    if (cut && mounted) backspace();
  }

  Future<void> _pastePlain() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text;
    if (text != null && text.isNotEmpty && mounted) paste(text);
  }

  void selectAll() {
    select((para: 0, offset: 0), model.end(model.paras.length - 1));
  }

  static int _previous(String text, int offset) =>
      offset - text.substring(0, offset).characters.last.length;
  static int _next(String text, int offset) =>
      offset + text.substring(offset).characters.first.length;
  static bool _isHigh(int unit) => unit >= 0xD800 && unit <= 0xDBFF;
  static bool _isLow(int unit) => unit >= 0xDC00 && unit <= 0xDFFF;

  Pos _step(Pos at, int by) {
    final text = model.paras[at.para].text;
    if (by < 0) {
      if (at.offset > 0) {
        return (para: at.para, offset: _previous(text, at.offset));
      }
      if (at.para > 0) return model.end(at.para - 1);
      return at;
    }
    if (at.offset < text.length) {
      return (para: at.para, offset: _next(text, at.offset));
    }
    if (at.para + 1 < model.paras.length) return (para: at.para + 1, offset: 0);
    return at;
  }

  void move(int by, {bool extend = false}) {
    if (!extend && collapsed) {
      final value = by > 0
          ? model.valueAt(caret)
          : caret.offset > 0
          ? model.valueAt((para: caret.para, offset: caret.offset - 1))
          : null;
      if (value != null) {
        return select((
          para: value.para,
          offset: by > 0 ? value.end : value.start,
        ));
      }
    }
    if (!extend && collapsed && _atEndEdge) {
      if (by > 0 && inside.value) {
        inside.value = false;
        return _syncIme();
      }
      if (by < 0 && !inside.value) {
        inside.value = true;
        return _syncIme();
      }
    }
    if (!extend && !collapsed) {
      final (a, b) = ordered;
      return select(by < 0 ? a : b);
    }
    final next = _step(caret, by);
    if (!extend && next == caret) return widget.onLeave?.call(by, null);
    if (extend) {
      if (next == caret) return widget.onExtend?.call(by);
      select(selection.value.base, next);
    } else {
      select(next);
      if (by < 0 && _atEndEdge) inside.value = false;
    }
  }

  int? _offsetAtX(int index, double x, bool fromTop) {
    final view = views[index];
    final paragraph = view?.renderParagraph;
    if (view == null || paragraph == null) return null;
    final y = fromTop ? 1.0 : paragraph.size.height - 1;
    return view.toModel(paragraph.getPositionForOffset(Offset(x, y)).offset).$1;
  }

  bool indentLines(int by) {
    final (a, b) = ordered;
    final lines = [
      for (var index = a.para; index <= b.para; index++)
        if (listed(model.paras[index].style)) index,
    ];
    for (final index in lines) {
      model.indentTo(
        index,
        (model.paras[index].indent + by).clamp(0, maxIndent),
      );
    }
    return lines.isNotEmpty;
  }

  void toggleFold(int index) {
    final folded = model.paras[index].style == BridgeTextStyle.folded;
    model.restyle(
      index,
      folded ? BridgeTextStyle.toggle : BridgeTextStyle.folded,
    );
    if (model.folded()[caret.para]) {
      select((para: index, offset: model.paras[index].text.length));
    }
  }

  void moveLine(int by, {bool extend = false}) {
    final view = views[caret.para];
    final paragraph = view?.renderParagraph;
    if (view == null || paragraph == null) return;
    final rendered = view.toRendered(caret.offset, inside.value);
    final position = TextPosition(offset: rendered);
    final line = paragraph.getFullHeightForCaret(position);
    final rect = paragraph.getOffsetForCaret(position, Rect.zero);
    _goalX ??= rect.dx;
    final y = rect.dy + line / 2 + by * line;
    Pos? target;
    if (y >= 0 && y < paragraph.size.height) {
      final offset = view.toModel(
        paragraph.getPositionForOffset(Offset(_goalX!, y)).offset,
      );
      target = (para: caret.para, offset: offset.$1);
    } else {
      final hidden = model.folded();
      var index = caret.para + by;
      while (index >= 0 && index < hidden.length && hidden[index]) {
        index += by;
      }
      if (index < 0 || index >= model.paras.length) {
        if (extend) {
          widget.onExtend?.call(by);
        } else {
          widget.onLeave?.call(by, _goalX);
        }
        return;
      }
      final goal = _goalX!;
      final offset = _offsetAtX(index, goal, by > 0);
      if (offset == null) {
        final request = widget.beginRequest?.call();
        WidgetsBinding.instance.addPostFrameCallback((_) {
          final landed = _offsetAtX(index, goal, by > 0);
          if (!mounted ||
              landed == null ||
              caret.para != index ||
              (request != null && !requestIsCurrent(request))) {
            return;
          }
          select(
            extend ? selection.value.base : (para: index, offset: landed),
            extend ? (para: index, offset: landed) : null,
            true,
          );
        });
      }
      target = (
        para: index,
        offset: offset ?? (by < 0 ? model.paras[index].text.length : 0),
      );
    }
    extend
        ? select(selection.value.base, target, true)
        : select(target, null, true);
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || composing != null) return KeyEventResult.ignored;
    if (widget.onKey?.call(event) == KeyEventResult.handled) {
      return KeyEventResult.handled;
    }
    final keys = HardwareKeyboard.instance;
    final meta = keys.isMetaPressed || keys.isControlPressed;
    final shift = keys.isShiftPressed;
    final key = event.logicalKey;
    if (meta && !keys.isAltPressed) {
      switch (key) {
        case LogicalKeyboardKey.keyA:
          selectAll();
        case LogicalKeyboardKey.keyB:
          toggle(BridgeMarkKind.bold);
        case LogicalKeyboardKey.keyI:
          toggle(BridgeMarkKind.italic);
        case LogicalKeyboardKey.keyE:
          toggle(BridgeMarkKind.code);
        case LogicalKeyboardKey.keyK when !keys.isShiftPressed:
          final (a, b) = ordered;
          final linked =
              linkAt(caret) != null ||
              (caret.offset > 0 &&
                  linkAt((para: caret.para, offset: caret.offset - 1)) != null);
          if (compare(a, b) == 0 && !linked) return KeyEventResult.ignored;
          editLink();
        case LogicalKeyboardKey.backslash:
          clearMarks();
        case LogicalKeyboardKey.keyC:
          _copy();
        case LogicalKeyboardKey.keyX:
          _copy(cut: true);
        case LogicalKeyboardKey.keyV:
          _pastePlain();
        default:
          return KeyEventResult.ignored;
      }
      return KeyEventResult.handled;
    }
    switch (key) {
      case LogicalKeyboardKey.arrowLeft:
        move(-1, extend: shift);
      case LogicalKeyboardKey.arrowRight:
        move(1, extend: shift);
      case LogicalKeyboardKey.arrowUp:
        moveLine(-1, extend: shift);
      case LogicalKeyboardKey.arrowDown:
        moveLine(1, extend: shift);
      case LogicalKeyboardKey.backspace:
        backspace();
      case LogicalKeyboardKey.delete:
        deleteForward();
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        enter(soft: shift);
      case LogicalKeyboardKey.tab:
        if (!indentLines(shift ? -1 : 1)) return KeyEventResult.ignored;
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  (Pos, bool)? hit(Offset global) {
    ParagraphViewState? nearest;
    var distance = double.infinity;
    for (final view in views.values) {
      final box = view.context.findRenderObject() as RenderBox?;
      if (box == null || !box.attached) continue;
      final local = box.globalToLocal(global);
      final d = local.dy < 0
          ? -local.dy
          : (local.dy > box.size.height ? local.dy - box.size.height : 0.0);
      if (d < distance) {
        distance = d;
        nearest = view;
      }
    }
    final paragraph = nearest?.renderParagraph;
    if (nearest == null || paragraph == null) return null;
    final (offset, inner) = nearest.toModel(
      paragraph.getPositionForOffset(paragraph.globalToLocal(global)).offset,
    );
    return ((para: nearest.widget.index, offset: offset), inner);
  }

  void down(PointerDownEvent event, LinkRun? link) {
    if (event.buttons == kSecondaryMouseButton) {
      _press = null;
      _menu(event.position);
      return;
    }
    _press = (event.position, link);
    focus.requestFocus();
    final at = hit(event.position);
    _pressedValue = at == null ? null : _valueUnder(event.position, at.$1);
    if (at == null) return;
    HardwareKeyboard.instance.isShiftPressed
        ? select(selection.value.base, at.$1)
        : select(at.$1);
    inside.value = at.$2;
  }

  void up(PointerUpEvent event) {
    final press = _press;
    _press = null;
    final value = _pressedValue;
    _pressedValue = null;
    if (press == null || (event.position - press.$1).distance > 4) return;
    final link = press.$2;
    if (link != null) {
      if (collapsed) widget.onLink?.call(link.url);
      return;
    }
    if (value != null) _editValue(value);
  }

  ValueRun? _valueUnder(Offset global, Pos at) {
    for (final offset in [at.offset, at.offset - 1]) {
      final value = model.valueAt((para: at.para, offset: offset));
      if (value == null) continue;
      final rect = _runRect(value.para, value.start, value.end);
      if (rect != null && rect.contains(global)) return value;
    }
    return null;
  }

  void _editValue(ValueRun run) {
    final rect = _runRect(run.para, run.start, run.end);
    if (rect != null) widget.onValue?.call(run, rect);
  }

  Pos _outside(Pos at) {
    final value = model.valueAt(at);
    return value != null && value.start < at.offset
        ? (para: at.para, offset: value.end)
        : at;
  }

  Rect? caretRect() =>
      views[caret.para]?.renderParagraph == null ? null : _caretRect(caret);

  Rect _caretRect(Pos at) {
    final view = views[at.para];
    final paragraph = view?.renderParagraph;
    if (view == null || paragraph == null) return Rect.zero;
    final local = view.caretRect(view.toRendered(at.offset, false));
    return Rect.fromPoints(
      paragraph.localToGlobal(local.topLeft),
      paragraph.localToGlobal(local.bottomRight),
    );
  }

  Rect? _runRect(int para, int start, int end) {
    final view = views[para];
    final paragraph = view?.renderParagraph;
    if (view == null || paragraph == null) return null;
    final boxes = paragraph.getBoxesForSelection(
      TextSelection(
        baseOffset: view.toRendered(start, true),
        extentOffset: view.toRendered(end, true),
      ),
    );
    if (boxes.isEmpty) return null;
    final rect = boxes
        .map((box) => box.toRect())
        .reduce((a, b) => a.expandToInclude(b));
    return Rect.fromPoints(
      paragraph.localToGlobal(rect.topLeft),
      paragraph.localToGlobal(rect.bottomRight),
    );
  }

  void drag(PointerMoveEvent event) {
    if (widget.onDragOut?.call(event.position) ?? false) return;
    final at = hit(event.position);
    if (at != null) select(selection.value.base, at.$1);
  }

  void _reveal() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final view = views[caret.para];
      final paragraph = view?.renderParagraph;
      if (!mounted || !focus.hasFocus || view == null || paragraph == null) {
        return;
      }
      paragraph.showOnScreen(
        rect: view.caretRect(view.toRendered(caret.offset, inside.value)),
      );
    });
  }

  void _syncIme() {
    _reveal();
    final c = caret;
    final text = model.paras[c.para].text;
    final s = selection.value;
    final within = s.base.para == c.para;
    _ime = TextEditingValue(
      text: text,
      selection: TextSelection(
        baseOffset: within ? s.base.offset : c.offset,
        extentOffset: c.offset,
      ),
    );
    _connection?.setEditingState(_ime);
    repaint.value++;
    _placeIme();
  }

  void _placeIme() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final connection = _connection;
      final view = views[caret.para];
      final paragraph = view?.renderParagraph;
      if (connection == null ||
          !connection.attached ||
          view == null ||
          paragraph == null ||
          !paragraph.attached) {
        return;
      }
      connection.setEditableSizeAndTransform(
        paragraph.size,
        paragraph.getTransformTo(null),
      );
      final c = composing;
      final offset = c != null
          ? c.at + c.text.length
          : view.toRendered(caret.offset, inside.value);
      connection.setCaretRect(view.caretRect(offset));
      if (c != null) {
        final boxes = paragraph.getBoxesForSelection(
          TextSelection(baseOffset: c.at, extentOffset: c.at + c.text.length),
        );
        if (boxes.isNotEmpty) {
          connection.setComposingRect(
            boxes
                .map((box) => box.toRect())
                .reduce((a, b) => a.expandToInclude(b)),
          );
        }
      }
    });
  }

  @override
  TextEditingValue? get currentTextEditingValue => _ime;

  @override
  AutofillScope? get currentAutofillScope => null;

  @override
  void updateEditingValue(TextEditingValue value) => _take(value);

  @override
  void updateEditingValueWithDeltas(List<TextEditingDelta> deltas) {
    var value = _ime;
    for (final delta in deltas) {
      value = delta.apply(value);
    }
    _take(value);
  }

  void _take(TextEditingValue value) {
    final index = caret.para;
    final text = model.paras[index].text;
    final composed = value.composing.isValid && !value.composing.isCollapsed;
    final outside = composed
        ? value.composing.textBefore(value.text) +
              value.composing.textAfter(value.text)
        : value.text;
    if (outside != text) {
      if (composing == null && !collapsed) {
        final (a, b) = ordered;
        select(model.delete(a, b));
      }
      _apply(model.paras[caret.para].text, outside, value);
    }
    if (composed) {
      composing = (
        para: caret.para,
        at: value.composing.start,
        text: value.composing.textInside(value.text),
      );
      _ime = value;
      repaint.value++;
      _placeIme();
      return;
    }
    final ended = composing != null;
    composing = null;
    if (outside == text && !ended) {
      _ime = value;
      return;
    }
    _syncIme();
  }

  void _apply(String before, String after, TextEditingValue value) {
    var start = 0;
    while (start < before.length &&
        start < after.length &&
        before.codeUnitAt(start) == after.codeUnitAt(start)) {
      start++;
    }
    var end = 0;
    while (end < before.length - start &&
        end < after.length - start &&
        before.codeUnitAt(before.length - 1 - end) ==
            after.codeUnitAt(after.length - 1 - end)) {
      end++;
    }
    final index = caret.para;
    final removed = (para: index, offset: before.length - end);
    final inserted = after.substring(start, after.length - end);
    if (removed.offset > start) {
      select((para: index, offset: start), removed);
      if (inserted.isEmpty) return backspace();
    } else if (!collapsed || caret != (para: index, offset: start)) {
      select((para: index, offset: start));
    }
    if (inserted.isNotEmpty) typeText(inserted);
  }

  @override
  void performAction(TextInputAction action) {
    if (action == TextInputAction.newline) enter();
  }

  @override
  void performSelector(String selectorName) {
    switch (selectorName) {
      case 'insertNewline:':
        enter();
      case 'insertLineBreak:':
        enter(soft: true);
      case 'deleteBackward:':
        backspace();
    }
  }

  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}

  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}

  @override
  void showAutocorrectionPromptRect(int start, int end) {}

  @override
  void connectionClosed() => _connection = null;

  @override
  Widget build(BuildContext context) => OverlayPortal(
    controller: _card,
    overlayChildBuilder: (context) => ValueListenableBuilder(
      valueListenable: hovered,
      builder: (context, shown, _) {
        if (shown == null) return const SizedBox.shrink();
        final (run, rect) = shown;
        return Positioned(
          left: rect.left,
          top: rect.bottom + 4,
          child: LinkCard(
            url: run.url,
            onEdit: () => editLink(run),
            onEnter: () => hoverLink(run, rect),
            onExit: leaveLink,
          ),
        );
      },
    ),
    child: _editor(),
  );

  Widget _editor() {
    final hidden = model.folded();
    final window = _window;
    final pinned = {selection.value.base.para, selection.value.extent.para};
    _built = {
      for (var index = 0; index < model.paras.length; index++)
        if (window == null || window.contains(index) || pinned.contains(index))
          index,
    };
    return Focus(
      focusNode: focus,
      onKeyEvent: _onKey,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (var index = 0; index < model.paras.length; index++)
            if (hidden[index])
              SizedBox.shrink(key: ObjectKey(model.paras[index]))
            else if (_built.contains(index))
              ParagraphView(
                key: ObjectKey(model.paras[index]),
                index: index,
                para: model.paras[index],
                editor: this,
              )
            else
              SizedBox(
                key: ObjectKey(model.paras[index]),
                height:
                    model.paras[index].height ?? _estimate(model.paras[index]),
              ),
        ],
      ),
    );
  }
}
