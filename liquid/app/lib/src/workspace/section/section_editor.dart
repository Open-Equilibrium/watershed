import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../after_build.dart';
import '../../agent/agents_section.dart' show AgentIcon;
import '../../agent/mention_menu.dart';
import '../../editing/line_field.dart';
import '../../editing/line_history.dart';
import '../../editing/lines.dart';
import '../../spelling/spelling.dart';
import '../../owns.dart';
import '../../menu.dart';
import '../../random_hex.dart';
import '../../rust/api/markdown.dart';
import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';
import '../../rust/third_party/liquid_core.dart' show CalloutKind;
import '../../shortcuts/keymap.dart';
import '../../theme/theme.dart';
import '../assign_choices.dart';
import '../page_find.dart';
import '../comments.dart';
import '../host_names.dart';
import '../writing_mentions.dart';
import '../paste.dart'
    show PageCopy, Pasted, readClipboard, writeClipboard, writePageCopy;
import '../workspace_state.dart';
import '../slash_commands.dart' show SlashCommand;
import '../turn_into.dart';
import 'callout.dart';
import 'section_links.dart';
import 'section_model.dart';
import 'section_spelling.dart';
import 'section_paragraph.dart';

part 'page_mentions.dart';
part 'agent_mention.dart';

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

typedef _Anchor = ({Para from, int fromAt, Para to, int toAt, String text});

typedef SectionCopy = ({PageCopy copy, String own, List<BridgeRun>? part});

abstract final class SectionMarkdown() {
  static (String, String) Function(List<BridgeParagraph> paragraphs) write = (
    paragraphs,
  ) => markdownOf(paragraphs: paragraphs);

  static List<BridgePasted> Function(String text, bool ours) read = (
    text,
    ours,
  ) => pastedMarkdown(text: text, ours: ours);

  static SectionCopy? _last;

  static Action<CopySelectionTextIntent> plainCopy(
    TextEditingController text,
  ) => _Before<CopySelectionTextIntent>((_) {
    if (!text.selection.isCollapsed) _last = null;
    return false;
  });

  static Future<void> copyText(String text) {
    _last = null;
    return writeClipboard(text);
  }

  static SectionCopy? checked(Pasted pasted) {
    if (_last?.copy != pasted.pageCopy) _last = null;
    return _last;
  }

  static Future<void> copy(
    (String, String) pair, {
    String? plain,
    List<BridgeRun>? part,
  }) async {
    String line(String text) {
      if (part == null) return text;
      final trimmed = text.replaceFirst(RegExp(r'\n$'), '');
      return trimmed.isEmpty ? part.map((run) => run.text).join() : trimmed;
    }

    _last = null;
    final copy = await writePageCopy(plain ?? pair.$1);
    if (copy != null) _last = (copy: copy, own: line(pair.$2), part: part);
  }
}

class const SectionEditor({
  super.key,
  required final SectionModel model,
  final FocusNode? focusNode,
  final WorkspaceState? workspace,
  final PageComments? comments,
  final String? Function()? view,
  final int? pageIndex,
  final void Function(int by)? onLeave,
  final bool Function(int by)? onAdjacent,
  final bool Function()? onJoinAbove,
  final void Function(int para)? onBreak,
  final void Function(int para)? onSlash,
  final VoidCallback? onTyped,
  final void Function(int para, BridgeBlockKind kind)? onTurnInto,
  final KeyEventResult Function(KeyEvent event)? onKey,
  final void Function(String url)? onLink,
  final bool Function(int start, String inserted)? onFormula,
  final void Function(ValueRun run, Rect rect)? onValue,
  final void Function(String problem)? onReport,
  final void Function(int by)? onExtend,
  final bool Function(Offset global)? onDragOut,
  final void Function()? onMove,
  final void Function(LinkRun link, String paragraph)? onOpenHere,
  final void Function(LinkRun link)? onShowAsEmbed,
  final Widget? Function(String paragraph)? under,
  final String? placeholder,
}) extends StatefulWidget {
  @override
  State<SectionEditor> createState() => SectionEditorState();
}

class SectionEditorState() extends State<SectionEditor> with Owns {
  late final model = widget.model;
  late final FocusNode focus = widget.focusNode ?? FocusNode();
  final _view = GlobalKey<LineFieldState>();
  final _history = NoLineHistory();
  final _card = OverlayPortalController();
  late final _mentions = widget.workspace == null
      ? null
      : _PageMentions(this, widget.workspace!);
  late final _look = SectionLook(
    model,
    caret: () => focus.hasFocus && collapsed ? caret : null,
    onDone: _toggleDone,
    onFold: toggleFold,
    mention: _mentions?.chip,
    onKind: (line, below) {
      if (_kinds(line) case final choices?) {
        unawaited(_showMenu(below, choices));
      }
    },
  );
  late TextEditingValue _last = model.field.value;
  var _inside = true;
  var _pointing = false;
  String? _calloutStart;
  Marks? _pending;
  (LinkRun, Rect)? _hovered;
  Timer? _unhover;

  late final _actions = {
    for (final action in <_Before<Intent>>[
      _Before<ExtendSelectionByCharacterIntent>(_byCharacter, _landed),
      _Before<ExtendSelectionToNextWordBoundaryIntent>(_leaves),
      _Before<ExtendSelectionVerticallyToAdjacentLineIntent>(_leavesLine),
      _Before<DeleteCharacterIntent>(_joins),
      _Before<DeleteToNextWordBoundaryIntent>(_joins),
      _Before<DeleteToLineBreakIntent>(_joins),
      _Before<CopySelectionTextIntent>((intent) {
        unawaited(_copy(cut: intent.collapseSelection));
        return true;
      }),
      _Before<PasteTextIntent>((_) {
        unawaited(_pastePlain());
        return true;
      }),
    ])
      action.intentType: action,
  };

  TextEditingController get _text => model.field;
  LineFieldState? get _field => _view.currentState;

  Selection get selection =>
      (base: model.at(math.max(0, _text.selection.baseOffset)), extent: caret);
  Pos get caret => model.at(math.max(0, _text.selection.extentOffset));
  bool get collapsed => _text.selection.isCollapsed;
  bool get mentioning => _mentions?.trigger != null;
  bool get _composing =>
      _text.value.composing.isValid && !_text.value.composing.isCollapsed;

  (Pos, Pos) get ordered {
    final (:base, :extent) = selection;
    return compare(base, extent) <= 0 ? (base, extent) : (extent, base);
  }

  @override
  void initState() {
    super.initState();
    model.addListener(_redraw);
    model.addListener(_relink);
    listen(_text, _moved);
    listen(focus, _focusChanged);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _look.restyled();
  }

  @override
  void dispose() {
    model
      ..removeListener(_redraw)
      ..removeListener(_relink)
      ..settle();
    _mentions?.dispose();
    _unhover?.cancel();
    if (widget.focusNode == null) focus.dispose();
    super.dispose();
  }

  void _focusChanged() {
    if (!focus.hasFocus) _mentions?.close();
    _redraw();
  }

  void _redraw() {
    if (mounted) setState(() {});
  }

  void select(Pos base, [Pos? extent]) {
    final selection = TextSelection(
      baseOffset: _offsetOf(base),
      extentOffset: _offsetOf(extent ?? base),
    );
    if (_field case final field?) {
      field.select(selection, null);
    } else {
      model.field.selection = selection;
    }
    _settle();
    widget.onMove?.call();
  }

  int _offsetOf(Pos at) {
    final para = at.para.clamp(0, model.paras.length - 1);
    return model.marker(para) +
        at.offset.clamp(0, model.paras[para].text.length);
  }

  void returnToName(String mark) {
    if (_mentions?.locate(mark) case final pos?) {
      place(pos);
      focus.requestFocus();
    }
  }

  void place(Pos at) => select(at);

  void placeAt(Offset point) {
    final field = _field;
    if (field == null) return;
    focus.requestFocus();
    place(model.at(field.offsetAt(point)));
  }

  int lineAt(Offset point) => switch (_field) {
    final field? => field.lines.lineAt(field.offsetAt(point)),
    null => 0,
  };

  void selectAll() =>
      select((para: 0, offset: 0), model.end(model.paras.length - 1));

  Rect? caretRect([Pos? at]) =>
      at == null ? _field?.caretRect : _field?.rectAt(model.flat(at) - 1);

  void _settle({bool inside = true}) {
    final changed = _inside != inside || _pending != null;
    _inside = inside;
    _pending = null;
    if (changed) _redraw();
  }

  void _moved() {
    final before = _last;
    final now = _text.value;
    if (now.text != before.text) return;
    _last = now;
    if (model.holding && !_composing) {
      model.settle();
      if (widget.onFormula?.call(now.selection.extentOffset, '') == true) {
        return;
      }
      _shortcut();
      _mentions?.typed();
      widget.onTyped?.call();
      return;
    }
    if (now.selection == before.selection) return;
    if (model.preview != null) _redraw();
    _calloutStart = null;
    _mentions?.close();
    final drawn = before.selection.isCollapsed && focus.hasFocus
        ? before.selection.extentOffset
        : -1;
    _settle(
      inside:
          !(_pointing &&
              now.selection.affinity == .downstream &&
              _closes(caret, drawn)),
    );
    widget.onMove?.call();
  }

  bool _closes(Pos at, int seenFrom) {
    final start = model.marker(at.para);
    final seen = seenFrom - start;
    return delimiters.keys.any(
      (kind) => model.paras[at.para]
          .spansOf(kind)
          .any(
            (span) =>
                span.end == at.offset && span.start <= seen && seen <= span.end,
          ),
    );
  }

  bool get _atEndEdge {
    final Pos(:para, :offset) = caret;
    if (offset == 0) return false;
    final after = model.paras[para].marksAt(offset);
    return model.paras[para]
        .marksAt(offset - 1)
        .keys
        .any((kind) => growing.contains(kind) && !after.containsKey(kind));
  }

  Marks _marks(Pos left, Pos right) {
    if (_pending case final pending?) return pending;
    if (left.offset == 0) return const {};
    final after = model.paras[right.para].marksAt(right.offset);
    return {
      for (final MapEntry(key: kind, value: mark)
          in model.paras[left.para].marksAt(left.offset - 1).entries)
        if (kind != .value &&
            kind != .mention &&
            (growing.contains(kind)
                ? _inside || after.containsKey(kind)
                : after[kind] == mark))
          kind: mark,
    };
  }

  void _edited(TextChange change, TextEditingValue before) {
    if (model.writing) {
      _last = _text.value;
      return;
    }
    final (:start, :removed, :inserted) = change;
    final callout = _calloutStart;
    _calloutStart = null;
    if (callout != null && inserted == ' ' && removed.isEmpty) {
      final at = model.at(start);
      if (at.offset == 0 && model.paras[at.para].callout?.id == callout) {
        model.show();
        return select(at);
      }
    }
    if (!_composing && inserted == '\n') {
      model.show();
      if (widget.onFormula?.call(start, inserted) == true) return;
      select(model.at(start), model.at(start + removed.length));
      return enter();
    }
    final end = model.at(start + removed.length);
    final replaces = before.selection.isValid && !before.selection.isCollapsed;
    model.typed(
      change,
      _marks(replaces ? model.at(start) : end, end),
      composing: _composing,
    );
    _last = _text.value;
    _settle();
    if (widget.onFormula?.call(start, inserted) == true) return;
    widget.onMove?.call();
    if (!_composing) _mentions?.typed();
    if (inserted.isNotEmpty && !_composing) {
      _shortcut();
      widget.onTyped?.call();
    }
  }

  void typeText(String text, [TextRange? range]) =>
      _field?.replace(range ?? _text.selection, text, .keyboard);

  static final _addressEnd = RegExp(
    r'(?:^|\s)(https?://\S+)$',
    caseSensitive: false,
  );

  void _linkBefore(Pos end) {
    final para = model.paras[end.para];
    final before = para.text.substring(0, end.offset);
    final raw = _addressEnd.firstMatch(before)?[1];
    if (raw == null || '`'.allMatches(before).length.isOdd) return;
    final start = end.offset - raw.length;
    final extra = {
      for (final (open, close) in [('(', ')'), ('[', ']'), ('{', '}')])
        close: close.allMatches(raw).length - open.allMatches(raw).length,
    };
    var length = raw.length;
    while (length > 0) {
      final last = raw[length - 1];
      if ((extra[last] ?? 0) > 0) {
        extra[last] = extra[last]! - 1;
      } else if (!'.,;:!?…’”'.contains(last)) {
        break;
      }
      length--;
    }
    final url = pastedAddress(raw.substring(0, length));
    if (url == null) return;
    end = (para: end.para, offset: start + length);
    for (final span in para.marks) {
      if (span.start < end.offset &&
          span.end > start &&
          (span.mark.kind == .code || span.mark.kind == .link)) {
        return;
      }
    }
    model.mark(
      (para: end.para, offset: start),
      end,
      BridgeMark(kind: .link, url: url),
      on: true,
    );
  }

  void _shortcut() {
    if (!collapsed) return;
    final at = caret;
    final Pos(para: index, :offset) = at;
    final para = model.paras[index];
    final before = para.text.substring(0, offset);
    if (before.endsWith(' ')) _linkBefore((para: index, offset: offset - 1));
    final start = (para: index, offset: 0);
    if (para.style == .paragraph) {
      if (shortcuts[before] case final style?) {
        model.change(() {
          model
            ..delete(start, at)
            ..restyle(index, style);
        });
        return select(start);
      }
    }
    if (para.style == .toggle && para.callout == null && para.text == before) {
      final kind = CalloutKind.values
          .where((kind) => '[!${kind.name}]' == before.toLowerCase())
          .firstOrNull;
      if (kind != null) {
        model.change(() {
          model
            ..delete(start, at)
            ..restyle(index, .paragraph)
            ..callOut(index, kind);
        });
        select(start);
        _calloutStart = para.callout?.id;
        return;
      }
    }
    if (before == '/' && para.text == '/' && widget.onSlash != null) {
      return widget.onSlash!(index);
    }
    final turn = widget.onTurnInto;
    if (turn != null && para.style == .paragraph && _plain(para)) {
      final kind = before == codeShortcut
          ? BridgeBlockKind.code
          : before == mathShortcut && para.text == mathShortcut
          ? BridgeBlockKind.math
          : null;
      if (kind != null) {
        select(model.delete(start, at));
        return turn(index, kind);
      }
    }
    for (final MapEntry(key: kind, value: mark) in delimiters.entries) {
      if (!before.endsWith(mark)) continue;
      final close = offset - mark.length;
      if (close < 1) continue;
      final open = before.lastIndexOf(mark, close - 1);
      if (open < 0 || open + mark.length > close) continue;
      final inner = before.substring(open + mark.length, close);
      if (inner.isEmpty || inner.trim() != inner) continue;
      if (kind == BridgeMarkKind.italic &&
          (before.endsWith('**') || (open > 0 && before[open - 1] == '*'))) {
        continue;
      }
      final from = (para: index, offset: open);
      final to = (para: index, offset: open + inner.length);
      model.change(() {
        model
          ..delete((para: index, offset: close), at)
          ..delete(from, (para: index, offset: open + mark.length));
        if (kind == BridgeMarkKind.code) {
          for (final link in para.spansOf(.link)) {
            if (link.start < to.offset && link.end > open) {
              model.mark(from, to, link.mark, on: false);
              break;
            }
          }
        }
        model.mark(from, to, BridgeMark(kind: kind), on: true);
      });
      select(to);
      return _settle(inside: false);
    }
  }

  void enter() {
    final (a, b) = ordered;
    final para = model.paras[a.para];
    final left =
        para.text.substring(0, a.offset) +
        model.paras[b.para].text.substring(b.offset);
    if (left == sectionBreak && a.para > 0 && widget.onBreak != null) {
      select(model.delete(a, b));
      return widget.onBreak!(a.para);
    }
    select(
      model.change(() {
        if (a == b) _linkBefore(a);
        final at = model.delete(a, b);
        final leaves = para.style != .paragraph || model.ends[at.para];
        if (left.isNotEmpty || !leaves) {
          return model.split(at);
        }
        if (listed(para.style) && para.indent > 0) {
          model.indentTo(at.para, para.indent - 1);
          return at;
        }
        para.style == .paragraph
            ? model.setCallout(at.para, at.para, null)
            : model.restyle(at.para, .paragraph);
        return at;
      }),
    );
  }

  void toggle(BridgeMarkKind kind) {
    if (collapsed) {
      final marks = {..._marks(caret, caret)};
      if (marks.remove(kind) == null) marks[kind] = BridgeMark(kind: kind);
      _pending = marks;
      return _redraw();
    }
    final (a, b) = ordered;
    model.mark(a, b, BridgeMark(kind: kind), on: !model.covered(a, b, kind));
  }

  void clearMarks() {
    if (collapsed) {
      _pending = {};
      return _redraw();
    }
    final (a, b) = ordered;
    model.clear(a, b);
  }

  List<BridgeParagraph> get _selected {
    final (a, b) = ordered;
    final inCallout = model.holdsCallout(a, b);
    return [
      for (var i = a.para; i <= b.para; i++)
        model.paras[i].slice(
          i == a.para ? a.offset : 0,
          i == b.para ? b.offset : model.paras[i].text.length,
          workspace: widget.workspace,
          inCallout: inCallout,
        ),
    ];
  }

  LinkRun? get _link {
    final (a, _) = ordered;
    return model.linkAt(a) ??
        (collapsed && a.offset > 0
            ? model.linkAt((para: a.para, offset: a.offset - 1))
            : null);
  }

  static String _oneLine(String text) =>
      text.replaceAll('\n', ' ').replaceAll(softBreak, ' ');

  void _pasteLink(String url, {String? title}) {
    final mark = BridgeMark(kind: .link, url: url);
    final (a, b) = ordered;
    if (!collapsed) {
      model.mark(a, b, mark, on: true);
      return select(b);
    }
    final text = title == null || title.trim().isEmpty
        ? linkHost(url)
        : _oneLine(title.trim());
    select(model.insert(a, text, {..._marks(a, a), .link: mark}));
  }

  void setLink(Pos a, Pos b, String old, LinkChoice choice) {
    if (choice.url.isEmpty) {
      return model.mark(a, b, BridgeMark(kind: .link, url: old), on: false);
    }
    final mark = BridgeMark(kind: .link, url: choice.url);
    final title = _oneLine(choice.title);
    if (title.isEmpty || title == _between(a, b)) {
      return model.mark(a, b, mark, on: true);
    }
    final marks = {
      ...model.paras[a.para].marksAt(a.offset),
      BridgeMarkKind.link: mark,
    };
    select(model.change(() => model.insert(model.delete(a, b), title, marks)));
  }

  _Anchor _anchor(Pos a, Pos b) => (
    from: model.paras[a.para],
    fromAt: a.offset,
    to: model.paras[b.para],
    toAt: b.offset,
    text: _between(a, b),
  );

  String _between(Pos a, Pos b) => [
    for (var i = a.para; i <= b.para; i++)
      model.paras[i].text.substring(
        i == a.para ? a.offset : 0,
        i == b.para ? b.offset : null,
      ),
  ].join('\n');

  int _placeOf(Para para) => model.paras.indexWhere(
    (now) => identical(now, para) || now.id.isNotEmpty && now.id == para.id,
  );

  (Pos, Pos)? _resolve(_Anchor anchor) {
    final a = (para: _placeOf(anchor.from), offset: anchor.fromAt);
    final b = (para: _placeOf(anchor.to), offset: anchor.toAt);
    if (a.para < 0 ||
        b.para < 0 ||
        compare(a, b) > 0 ||
        a.offset > model.paras[a.para].text.length ||
        b.offset > model.paras[b.para].text.length) {
      return null;
    }
    return _between(a, b) == anchor.text ? (a, b) : null;
  }

  Future<void> editLink([LinkRun? run]) async {
    _hover(null);
    run ??= _link;
    final (a, b) = run == null
        ? ordered
        : (
            (para: run.para, offset: run.start),
            (para: run.para, offset: run.end),
          );
    final kept = _anchor(a, b);
    final choice = await pickLink(
      context,
      title: run == null ? null : kept.text,
      url: run?.url ?? '',
    );
    if (choice == null || !mounted) return;
    final span = _resolve(kept);
    if (span == null) {
      return widget.onReport?.call(
        'The text changed while the dialog was open; the link was not set.',
      );
    }
    if (run == null) {
      select(span.$1, span.$2);
      _pasteLink(choice.url);
    } else {
      setLink(span.$1, span.$2, run.url, choice);
    }
    focus.requestFocus();
  }

  Rect? _rectOf(int para, int start, int end) => _field?.rectOf(
    TextRange(start: model.marker(para) + start, end: model.marker(para) + end),
  );

  void _hover((LinkRun, Rect)? link) {
    _unhover?.cancel();
    if (link != null) _card.show();
    setState(() => _hovered = link);
  }

  void _pointed(Object? tag) {
    if (tag is! LinkRun) return _leaveLink();
    if (_rectOf(tag.para, tag.start, tag.end) case final rect?) {
      _hover((tag, rect));
    }
  }

  void _relink() {
    final run = _hovered?.$1;
    if (run != null &&
        (run.para >= model.paras.length ||
            !model.linksOf(run.para).contains(run))) {
      _hover(null);
    }
  }

  VoidCallback? _openHere(LinkRun run) {
    final id = model.paras[run.para].id;
    final open = widget.onOpenHere;
    if (open == null || id.isEmpty || !isWebAddress(run.url)) return null;
    return () {
      _hover(null);
      open(run, id);
    };
  }

  void _leaveLink() {
    _unhover?.cancel();
    if (!mounted) return;
    _unhover = Timer(const Duration(milliseconds: 300), () => _hover(null));
  }

  void _tapped(Object tag) {
    if (tag is Pos) return _mentions?.open(tag);
    if (tag is LinkRun) return widget.onLink?.call(tag.url);
    if (tag is! ValueRun) return;
    if (_rectOf(tag.para, tag.start, tag.end) case final rect?) {
      widget.onValue?.call(tag, rect);
    }
  }

  Pos? get _mention {
    if (!collapsed) return null;
    final at = caret;
    for (final pos in [at, (para: at.para, offset: at.offset - 1)]) {
      if (_mentions?.targetAt(pos) != null) return pos;
    }
    return null;
  }

  Future<void> _showMenu(Offset at, Choices choices) async {
    final chosen = await showContextMenu<VoidCallback>(context, at, choices);
    chosen?.call();
  }

  Choices? _kinds(int line) {
    final para = model.paras[line];
    final kind = para.callout?.kind;
    if (kind == null) return null;
    return (choose) => calloutMenu(
      kind,
      (kind) => choose(() {
        final now = _placeOf(para);
        if (now >= 0) model.turnCallout(now, kind);
      }),
    );
  }

  bool _plain(Para line) => switch (line.style) {
    .done || .toggle || .folded => false,
    _ => line.marks.isEmpty && line.indent == 0 && line.callout == null,
  };

  Choices _turnLines() {
    final (a, b) = ordered;
    final lines = model.paras.sublist(a.para, b.para + 1);
    final done = lines.any((line) => line.style == .done);
    return (choose) => [
      turnMenu(
        choose,
        current: (kind) => lines.every(
          (line) =>
              kind.block == null &&
              kind.callout == (line.callout != null) &&
              (kind.callout ||
                  line.style == kind.style ||
                  kind.style == .todo && line.style == .done),
        ),
        refused: (kind) => switch (kind) {
          SlashCommand(block: _?) when lines.length > 1 =>
            'Turns one paragraph at a time',
          SlashCommand(block: _?) =>
            _plain(lines.single) ? null : losesBy(kind),
          SlashCommand(callout: true) || SlashCommand(style: .todo) => null,
          _ => done ? losesBy(kind) : null,
        },
        onTurn: _turnTo,
      ),
    ];
  }

  void _turnTo(SlashCommand kind) {
    final (a, b) = ordered;
    if (kind.block case final block?) {
      return widget.onTurnInto?.call(a.para, block);
    }
    model.change(() {
      for (var at = a.para; at <= b.para && !kind.callout; at++) {
        if (model.paras[at].style != .done) model.restyle(at, kind.style!);
      }
      model.setCallout(
        a.para,
        b.para,
        kind.callout ? BridgeCallout(kind: .note, id: randomHex(16)) : null,
      );
    });
  }

  Future<void> _menu(Offset at, Choices spelling) async {
    final views = widget.workspace?.currentPage.value;
    final id = widget.view?.call();
    final (a, b) = ordered;
    final whole = a.para == 0 && b.para == model.paras.length - 1;
    final turn = views != null && id != null && (whole || views.inRange(id))
        ? await turnInto(views, id, caret: true)
        : _turnLines();
    if (!mounted) return;
    final kinds = _kinds(caret.para);
    final selected = !collapsed;
    final run = _link;
    const none = 'Select some text first';
    return _showMenu(
      at,
      (choose) => [
        ...spelling(choose),
        if (_mention case final pos?)
          MenuRow(
            label: _mentions!.targetAt(pos)!.startsWith('date:')
                ? 'Change date…'
                : _mentions.targetAt(pos)!.startsWith('agent:')
                ? 'Agent…'
                : 'Open Page',
            onTap: () => choose(() => _mentions.open(pos)),
          ),
        ...?turn?.call(choose),
        MenuRow(
          label: 'Cut',
          detail: shownKeys('⌘X'),
          onTap: selected ? () => choose(() => _copy(cut: true)) : null,
          disabledReason: selected ? null : none,
        ),
        MenuRow(
          label: 'Copy',
          detail: shownKeys('⌘C'),
          onTap: selected ? () => choose(_copy) : null,
          disabledReason: selected ? null : none,
        ),
        MenuRow(
          label: 'Paste',
          detail: shownKeys('⌘V'),
          onTap: () => choose(_pastePlain),
        ),
        const MenuDivider(),
        if (run != null) ...[
          MenuRow(
            label: 'Open link',
            onTap: () => choose(() => widget.onLink?.call(run.url)),
          ),
          if (_openHere(run) case final open?)
            MenuRow(label: 'Open here', onTap: () => choose(open)),
          const MenuDivider(),
        ],
        MenuRow(
          label: run != null ? 'Edit link…' : 'Add link…',
          detail: selected ? shownKeys('⌘K') : null,
          onTap: selected || run != null
              ? () => choose(() => editLink(run))
              : null,
          disabledReason: selected || run != null ? null : none,
        ),
        if (run != null) ...[
          MenuRow(
            label: 'Copy link',
            onTap: () => choose(() => writeClipboard(run.url)),
          ),
          if (isWebAddress(run.url))
            MenuRow(
              label: 'Show as embed',
              onTap: () => choose(() => widget.onShowAsEmbed?.call(run)),
            ),
        ],
        MenuRow(
          label: 'Clear formatting',
          detail: Keymap.of(context).label(.clearFormatting),
          onTap: selected ? () => choose(clearMarks) : null,
          disabledReason: selected ? null : none,
        ),
        if (kinds != null)
          MenuRow.submenu(label: 'Callout', submenu: kinds(choose)),
      ],
    );
  }

  void _menuAtCaret() {
    if (caretRect() case final rect?) {
      _field?.widget.onMenu?.call(rect.bottomLeft);
    }
  }

  void paste(
    String text, {
    String? linkTitle,
    List<BridgePasted>? parsed,
    SectionCopy? copy,
  }) {
    final plain = text.replaceAll('\r\n', '\n');
    if (pastedAddress(text) case final url? when !collapsed || copy == null) {
      return _pasteLink(url, title: linkTitle);
    }
    final (a, b) = ordered;
    if (copy?.part case final runs?
        when !runs.any((it) => it.marks.any((mark) => mark.kind == .value))) {
      return select(model.change(() => _insertRuns(model.delete(a, b), runs)));
    }
    final Para(:style, :callout) = model.paras[caret.para];
    final items =
        parsed ?? SectionMarkdown.read(copy?.own ?? plain, copy != null);
    select(
      model.change(() {
        var at = _insertPasted(model.delete(a, b), items);
        if (!(copy?.own ?? plain).endsWith('\n')) return at;
        at = model.split(at);
        model.restyle(at.para, style);
        if (model.paras[at.para].callout != callout) {
          model.setCallout(at.para, at.para, null);
        }
        return at;
      }),
    );
  }

  Pos _insertRuns(Pos at, List<BridgeRun> runs) {
    for (final run in runs) {
      at = model.insert(at, run.text, {
        for (final mark in run.marks) mark.kind: _pastedMark(mark),
      });
    }
    return at;
  }

  BridgeMark _pastedMark(BridgeMark mark) {
    final target = mark.url;
    if (mark.kind != .mention || !target!.startsWith('agent:')) return mark;
    return BridgeMark(
      kind: .mention,
      url: target.replaceFirst(agentName(target).key, newId()),
      shown: mark.shown,
    );
  }

  Pos _insertPasted(Pos at, List<BridgePasted> items) {
    BridgeParagraph plain(String text) => BridgeParagraph(
      id: '',
      style: .paragraph,
      indent: 0,
      runs: [BridgeRun(text: text, marks: const [])],
    );
    final lines = [
      for (final BridgePasted(:kind, :paragraph, :text, :language) in items)
        ...switch (kind) {
          .paragraph => [paragraph],
          .table => [
            for (final row in text.split('\n'))
              plain(row.replaceAll('\t', ' | ')),
          ],
          .code => [
            for (final line in ['```$language', ...text.split('\n'), '```'])
              plain(line),
          ],
          .image => const <BridgeParagraph>[],
          .math => [
            for (final line in [r'$$', ...text.split('\n'), r'$$']) plain(line),
          ],
        },
    ];
    final home = model.paras[at.para].callout;
    final fresh = <String, BridgeCallout>{};
    for (final (index, line) in lines.indexed) {
      if (index > 0) at = model.split(at);
      if (index > 0 ||
          at.offset == 0 &&
              (line.style != .paragraph || line.callout != null)) {
        model.restyle(at.para, line.style);
        if (index > 0 || line.indent > 0) model.indentTo(at.para, line.indent);
        var callout = home;
        if (line.callout case BridgeCallout(:final kind, :final id)) {
          callout = fresh[id] ??= BridgeCallout(kind: kind, id: randomHex(16));
        }
        model.setCallout(at.para, at.para, callout);
      }
      at = _insertRuns(at, line.runs);
    }
    return at;
  }

  Future<void> _copy({bool cut = false}) async {
    if (collapsed) return;
    final at = _text.value;
    final (a, b) = ordered;
    final lines = _selected;
    final part =
        a.para == b.para &&
            b.offset - a.offset < model.paras[a.para].text.length
        ? lines.single.runs
        : null;
    final markdown = SectionMarkdown.write([
      if (part != null)
        BridgeParagraph(id: '', style: .paragraph, indent: 0, runs: part)
      else
        ...lines,
    ]);
    String shown(int i, BridgeParagraph line) {
      final index = a.para + i;
      final text = Para.shownRuns(line.runs);
      if (index == a.para && a.offset != 0 ||
          index == b.para && b.offset != model.paras[index].text.length) {
        return text;
      }
      return switch (line.style) {
        .done => '- [x] $text',
        .todo => '- [ ] $text',
        .bullet => '• $text',
        .numbered => '${model.numbers[index]}. $text',
        _ => text,
      };
    }

    await SectionMarkdown.copy(
      markdown,
      plain: [for (final (i, line) in lines.indexed) shown(i, line)].join('\n'),
      part: part,
    );
    if (cut && mounted && _text.value == at) typeText('');
  }

  Future<void> _pastePlain() async {
    final at = _text.value;
    final data = await readClipboard();
    final copy = SectionMarkdown.checked(data);
    final text = data.text;
    if (text != null && text.isNotEmpty && mounted && _text.value == at) {
      paste(text, copy: copy);
    }
  }

  bool indentLines(int by) {
    final (a, b) = ordered;
    final lines = [
      for (var index = a.para; index <= b.para; index++)
        if (listed(model.paras[index].style)) index,
    ];
    model.change(() {
      for (final index in lines) {
        model.indentTo(
          index,
          (model.paras[index].indent + by).clamp(0, maxIndent),
        );
      }
    });
    return lines.isNotEmpty;
  }

  void toggleFold(int index) {
    final folded = model.paras[index].style == .folded;
    model.restyle(index, folded ? .toggle : .folded);
    if (model.hidden[caret.para]) select(model.end(index));
  }

  void _toggleDone(int index) =>
      model.restyle(index, model.paras[index].style == .done ? .todo : .done);

  bool _ends(Pos at) =>
      at.offset == model.paras[at.para].text.length &&
      model.hidden.skip(at.para + 1).every((hidden) => hidden);

  bool _leaves(DirectionalCaretMovementIntent intent) {
    if (intent.collapseSelection && !collapsed) return false;
    final at = caret;
    if (intent.forward ? !_ends(at) : model.flat(at) > 1) return false;
    return _leave(intent);
  }

  bool _leavesLine(DirectionalCaretMovementIntent intent) {
    if (_field?.extentOnEdgeLine(first: !intent.forward) != true) return false;
    final by = intent.forward ? 1 : -1;
    if (intent.collapseSelection && widget.onAdjacent?.call(by) == true) {
      return true;
    }
    return _leave(intent);
  }

  bool _leave(DirectionalCaretMovementIntent intent) {
    final by = intent.forward ? 1 : -1;
    (intent.collapseSelection ? widget.onLeave : widget.onExtend)?.call(by);
    return true;
  }

  bool _byCharacter(ExtendSelectionByCharacterIntent intent) {
    if (intent.collapseSelection &&
        collapsed &&
        _inside == intent.forward &&
        _atEndEdge) {
      _settle(inside: !intent.forward);
      return true;
    }
    return _leaves(intent);
  }

  void _landed(ExtendSelectionByCharacterIntent intent) {
    if (intent.collapseSelection && !intent.forward && _atEndEdge) {
      _settle(inside: false);
    }
  }

  bool _joins(DirectionalTextEditingIntent intent) {
    if (!collapsed) return false;
    final at = caret;
    final para = model.paras[at.para];
    if (intent.forward) {
      if (at.offset < para.text.length) return false;
      if (at.para + 1 < model.paras.length) _join(at.para + 1);
      return true;
    }
    if (at.offset > 0) return false;
    if (model.begins[at.para]) {
      model.turnCallout(at.para, null);
      return true;
    }
    if (at.para == 0 && (widget.onJoinAbove?.call() ?? false)) return true;
    if (para.style != .paragraph) {
      model.restyle(at.para, .paragraph);
    } else if (at.para > 0) {
      _join(at.para);
    }
    return true;
  }

  void _join(int para) => select(
    model.change(() {
      for (final index in [para - 1, para]) {
        model.unfold(index);
      }
      return model.delete(model.end(para - 1), (para: para, offset: 0));
    }),
  );

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || _composing) return .ignored;
    if (_mentions case final offers?
        when offers.handle(event, offers.take) == .handled) {
      return .handled;
    }
    if (widget.onKey?.call(event) == .handled) {
      return .handled;
    }
    final keys = HardwareKeyboard.instance;
    final shift = keys.isShiftPressed;
    final key = event.logicalKey;
    if (Keymap.of(context).pressed(event, .clearFormatting)) {
      clearMarks();
      return .handled;
    }
    if (keys.isAltPressed) return .ignored;
    if (keys.isMetaPressed || keys.isControlPressed) {
      switch (key) {
        case .enter || .numpadEnter
            when keys.isControlPressed && defaultTargetPlatform == .macOS:
          _menuAtCaret();
        case .keyA when !shift:
          selectAll();
        case .keyB when !shift:
          toggle(.bold);
        case .keyI:
          toggle(.italic);
        case .keyE when !shift:
          toggle(.code);
        case .keyK when !shift && !collapsed:
          unawaited(editLink());
        case .keyC:
          unawaited(_copy());
        case .keyX when !shift:
          unawaited(_copy(cut: true));
        case .keyV:
          unawaited(_pastePlain());
        default:
          return .ignored;
      }
      return .handled;
    }
    switch (key) {
      case .enter || .numpadEnter:
        shift ? typeText(softBreak) : enter();
      case .contextMenu:
        _menuAtCaret();
      case .f10 when shift:
        _menuAtCaret();
      case .tab:
        final by = shift ? -1 : 1;
        if (indentLines(by)) return .handled;
        if (!collapsed ||
            !(shift ? model.flat(caret) <= 1 : _ends(caret)) ||
            widget.onAdjacent?.call(by) != true) {
          return .ignored;
        }
      default:
        return .ignored;
    }
    return .handled;
  }

  SpokenText _spoken() {
    final speech = SpokenText();
    for (final (line, para) in model.paras.indexed) {
      if (line > 0) speech.write('\n');
      final kind = switch (para.style) {
        .paragraph => '',
        .heading1 => 'Heading 1',
        .heading2 => 'Heading 2',
        .heading3 => 'Heading 3',
        .bullet => 'Bullet',
        .numbered => 'Number ${model.numbers[line]}',
        .todo => 'To-do, unchecked',
        .done => 'To-do, checked',
        .quote => 'Quote',
        .toggle => 'Expanded',
        .folded => 'Collapsed',
      };
      if (kind.isNotEmpty) speech.write('$kind: ', replaces: 0);
      final paragraph = para.slice(
        0,
        para.text.length,
        workspace: widget.workspace,
      );
      for (final run in paragraph.runs) {
        if (run.marks.any((mark) => mark.kind == .added)) {
          speech.write('added: ', replaces: 0);
        } else if (run.marks.any((mark) => mark.kind == .removed)) {
          speech.write('removed: ', replaces: 0);
        }
        final text = run.text;
        final mark = Para.inlineMark(run);
        if (mark == null) {
          speech.write(text);
          continue;
        }
        final shown = mark.shown;
        final label = shown == null || shown.isEmpty
            ? mark.problem ?? '–'
            : shown;
        var from = 0;
        for (final match in '\uFFFC'.allMatches(text)) {
          speech.write(text.substring(from, match.start));
          speech.write(label, replaces: 1);
          from = match.end;
        }
        speech.write(text.substring(from));
      }
    }
    return speech;
  }

  @override
  Widget build(BuildContext context) {
    final range = FindOnPage.range(context, widget.view?.call());
    model.preview = focus.hasFocus && model.preview != null
        ? caret.para
        : range == null
        ? null
        : model.at(range.start).para;
    _look.prepare(context, inside: _inside, placeholder: widget.placeholder);
    final field = OverlayPortal(
      controller: _card,
      overlayChildBuilder: (context) => switch (_hovered) {
        null => const SizedBox.shrink(),
        (final run, final rect) => Positioned(
          left: rect.left,
          top: rect.bottom + 4,
          child: LinkCard(
            url: run.url,
            onEdit: () => unawaited(editLink(run)),
            onOpenHere: _openHere(run),
            onEnter: () => _hover((run, rect)),
            onExit: _leaveLink,
          ),
        ),
      },
      child: Listener(
        onPointerDown: (_) => _pointing = true,
        onPointerUp: (_) => scheduleMicrotask(() => _pointing = false),
        onPointerCancel: (_) => _pointing = false,
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onKeyEvent: _onKey,
          child: Actions(
            actions: _actions,
            child: Spelling(
              text: _text,
              focus: focus,
              lines: _view,
              formatting: model,
              menu: _menu,
              pageIndex: widget.pageIndex,
              exclude: (line) =>
                  model.hidden[line] ? null : skipped(model.paras[line]),
              correct: (range, word) => select(model.correct(range, word)),
              builder: (spelling) => LineField(
                marks: FindOnPage.marks(
                  context,
                  widget.view?.call(),
                  _view,
                  spelling.marks,
                ),
                onLines: spelling.changed,
                onVisible: spelling.visible,
                key: _view,
                controller: _text,
                focusNode: focus,
                style: Theme.of(context).textTheme.bodyLarge!,
                prose: true,
                height: .whole,
                history: _history,
                look: _look.of,
                box: _look.box,
                row: (_, line) => line < model.paras.length
                    ? widget.under?.call(model.paras[line].id)
                    : null,
                onEdit: _edited,
                onHover: _pointed,
                onTag: _tapped,
                onDrag: widget.onDragOut,
                onMenu: spelling.show,
                label: 'Text',
                spoken: _spoken,
                semanticHint: _text.text.isEmpty ? widget.placeholder : null,
              ),
            ),
          ),
        ),
      ),
    );
    final mentions = _mentions;
    return mentions == null
        ? field
        : OverlayPortal.overlayChildLayoutBuilder(
            controller: mentions.menu,
            overlayChildBuilder: mentions.overlay,
            child: field,
          );
  }
}

class _Before<T extends Intent>(
  final bool Function(T intent) take, [
  final void Function(T intent)? after,
]) extends Action<T> {
  @override
  Object? invoke(T intent) {
    if (take(intent)) return null;
    final result = callingAction?.invoke(intent);
    after?.call(intent);
    return result;
  }
}
