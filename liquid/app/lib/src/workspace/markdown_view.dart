import 'dart:async';
import 'dart:math' show min;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../found_text.dart';
import '../highlight.dart';
import '../latex.dart';
import '../session/assistant_citation.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../controls.dart';
import 'chat_code.dart';
import 'chat_table.dart';
import 'same_content.dart';
import 'section/callout.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_paragraph.dart';

abstract final class ChatMarkdown() {
  static List<BridgePasted> Function(String text) read = (text) =>
      chatMarkdown(text: text);
  static List<int> Function(String text) tasks = (text) =>
      chatMarkdownTasks(text: text);
  static BridgeGrowingMarkdown Function() grow = BridgeGrowingMarkdown.new;
}

List<List<String>> _tableRows(String text) => [
  for (final line in text.split('\n')) line.split('\t'),
];

List<String> _listMarkers(List<BridgePasted> blocks) {
  final numbers = <int>[];
  return [
    for (final block in blocks)
      block.kind == .paragraph ? _markerOf(block.paragraph, numbers) : '',
  ];
}

String _markerOf(BridgeParagraph paragraph, List<int> numbers) {
  final level = paragraph.indent;
  if (paragraph.style != .numbered) {
    if (numbers.length > level) numbers.length = level;
    return paragraph.style == .bullet ? '•' : '';
  }
  if (numbers.length > level + 1) numbers.length = level + 1;
  while (numbers.length <= level) {
    numbers.add(0);
  }
  return '${++numbers[level]}.';
}

String chatMarkdownPlainText(String text) {
  final blocks = ChatMarkdown.read(text);
  final markers = _listMarkers(blocks);
  return [
    for (final (index, block) in blocks.indexed)
      switch (block.kind) {
        BridgePastedKind.paragraph =>
          markers[index] + block.paragraph.runs.map((run) => run.text).join(),
        BridgePastedKind.table => _tableRows(
          block.text,
        ).expand((row) => row).join(),
        BridgePastedKind.image => '',
        _ => block.text,
      },
  ].join();
}

List<String> chatMarkdownTexts(String text) => [
  for (final block in ChatMarkdown.read(text))
    ...switch (block.kind) {
      BridgePastedKind.paragraph => [
        block.paragraph.runs.map((run) => run.text).join(),
      ],
      BridgePastedKind.table => _tableRows(block.text).expand((row) => row),
      BridgePastedKind.code => [block.text],
      BridgePastedKind.image when _onWeb(block.source ?? '') => [
        block.text.isEmpty ? block.source! : block.text,
      ],
      _ => const <String>[],
    },
];

bool _onWeb(String source) =>
    source.startsWith('http://') || source.startsWith('https://');

typedef MarkdownPicture = ({String source, String name});

class const MarkdownView({
  super.key,
  required final String text,
  final bool chat = false,
  final void Function(int task, bool done)? onTask,
  final Widget Function(String page, String block, Widget link)? embed,
  final void Function(String page)? openPage,
  final ValueChanged<String>? openCode,
  final OpenSourceTab? openSource,
  final ValueChanged<String>? onCite,
  final ValueGetter<ValueChanged<String>?>? askAside,
  final Widget Function(List<MarkdownPicture> pictures, int index)? picture,
  final bool runnable = false,
}) extends StatefulWidget {
  @override
  State<MarkdownView> createState() => _MarkdownViewState();
}

const _sheet = 32;

class _Block(final BridgePasted item) {
  var marker = '';
  var begins = false;
  var ends = false;
  var numbers = const <int>[];
  var task = 0;
  var tasks = 0;
  var pictures = 0;
  final taps = <TapGestureRecognizer>[];
  Widget? widget;

  void edge({required bool begins, required bool ends}) {
    if (begins != this.begins || ends != this.ends) forget();
    this.begins = begins;
    this.ends = ends;
  }

  void forget() {
    widget = null;
    for (final tap in taps) {
      tap.dispose();
    }
    taps.clear();
  }
}

class _MarkdownViewState() extends State<MarkdownView> {
  final _blocks = <_Block>[];
  final _pictures = <MarkdownPicture>[];
  final _sheets = <_Sheet>[];
  BridgeGrowingMarkdown? _growing;
  final _body = GlobalKey();
  final _citeFocus = FocusNode(debugLabel: 'Cite toolbar');
  OverlayEntry? _toolbar;
  var _selected = '';
  var _anchor = Offset.zero;
  var _focusingCite = false;
  late FoundMarks _marks;

  @override
  void initState() {
    super.initState();
    _readWhole();
  }

  @override
  void didUpdateWidget(MarkdownView old) {
    super.didUpdateWidget(old);
    final MarkdownView(:text, :chat, :runnable) = widget;
    if (chat != old.chat || (widget.onTask == null) != (old.onTask == null)) {
      _forget();
    }
    final grew = text.length > old.text.length && text.startsWith(old.text);
    if (chat && old.chat && grew && !runnable) {
      _readGrown(old.text.length);
    } else if (text != old.text ||
        chat != old.chat ||
        runnable != old.runnable) {
      _readWhole();
    }
    if (runnable != old.runnable) {
      for (final block in _blocks) {
        if (block.item.kind == .code) block.forget();
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _forget();
  }

  @override
  void dispose() {
    _dismissToolbar();
    _citeFocus.dispose();
    _forget();
    _growing?.dispose();
    super.dispose();
  }

  void _forget() {
    for (final block in _blocks) {
      block.forget();
    }
  }

  void _readWhole() {
    _growing?.dispose();
    _growing = null;
    final items = widget.chat
        ? ChatMarkdown.read(widget.text)
        : SectionMarkdown.read(widget.text, true);
    _show(items);
  }

  void _show(List<BridgePasted> items) {
    var same = 0;
    while (same < items.length &&
        same < _blocks.length &&
        sameContent(items[same], _blocks[same].item)) {
      same++;
    }
    _replace(same, _blocks.length - same, items.sublist(same));
    _place(same);
  }

  void _readGrown(int from) {
    var growing = _growing;
    if (growing == null) {
      growing = _growing = ChatMarkdown.grow();
      from = 0;
    }
    final patches = growing.add(piece: widget.text.substring(from));
    if (from == 0) {
      return _show([for (final patch in patches) ...patch.blocks]);
    }
    var first = _blocks.length;
    for (final BridgeMarkdownPatch(:at, :removed, :blocks) in patches) {
      _replace(at, removed, blocks);
      first = min(first, at);
    }
    _place(first);
  }

  void _replace(int at, int removed, List<BridgePasted> items) {
    for (final block in _blocks.getRange(at, at + removed)) {
      block.forget();
    }
    _blocks.replaceRange(at, at + removed, items.map(_Block.new));
  }

  void _place(int from) {
    final before = from == 0 ? null : _blocks[from - 1];
    var above = before;
    final numbers = [...?before?.numbers];
    var tasks = before?.tasks ?? 0;
    _pictures.length = before?.pictures ?? 0;
    for (final block in _blocks.skip(from)) {
      final BridgePasted(:kind, :paragraph, :source, :text) = block.item;
      final line = kind == .paragraph;
      if (above?.item.paragraph.callout?.id != paragraph.callout?.id) {
        numbers.clear();
      }
      final marker = line ? _markerOf(paragraph, numbers) : '';
      if (block.marker != marker || block.task != tasks) block.forget();
      block
        ..marker = marker
        ..task = tasks;
      if (line && (paragraph.style == .todo || paragraph.style == .done)) {
        tasks++;
      }
      if (kind == .image && !_onWeb(source ?? '')) {
        _pictures.add((source: source ?? '', name: text));
      }
      block
        ..numbers = [...numbers]
        ..tasks = tasks
        ..pictures = _pictures.length;
      _seam(above, block);
      above = block;
    }
    _seam(above, null);
  }

  static void _seam(_Block? above, _Block? below) {
    final over = above?.item.paragraph.callout?.id;
    final under = below?.item.paragraph.callout?.id;
    above?.edge(begins: above.begins, ends: over != null && over != under);
    below?.edge(begins: under != null && over != under, ends: below.ends);
  }

  void _dismissToolbar() {
    _toolbar?.remove();
    _toolbar = null;
  }

  void _selectionChanged(String? content) {
    if (content == null && _focusingCite) return;
    _selected = content ?? '';
    final region = _body.currentContext
        ?.findAncestorStateOfType<SelectableRegionState>();
    if (widget.onCite == null || region == null || _selected.isEmpty) {
      _dismissToolbar();
      return;
    }
    _anchor = region.contextMenuAnchors.primaryAnchor;
    if (_toolbar case final toolbar?) {
      toolbar.markNeedsBuild();
      return;
    }
    _toolbar = OverlayEntry(
      builder: (_) => _CiteToolbar(
        anchor: _anchor,
        tooLong: _selected.length > assistantCitationMaxLength,
        focus: _citeFocus,
        onCite: () => _act(region, widget.onCite),
        onAskAside: switch (widget.askAside?.call()) {
          final ask? => () => _act(region, ask),
          null => null,
        },
        onDismiss: _dismissToolbar,
      ),
    );
    Overlay.of(context).insert(_toolbar!);
  }

  void _act(SelectableRegionState? region, ValueChanged<String>? act) {
    final selected = _selected;
    _dismissToolbar();
    region?.clearSelection();
    region?.hideToolbar();
    act?.call(selected);
  }

  TapGestureRecognizer? _open(_Block block, String? url) {
    if (url == null) return null;
    final page = liquidReference(url)?.page;
    final code = codeReference(url);
    final source = sourceReference(url);
    final tap = TapGestureRecognizer()
      ..onTap = () {
        final MarkdownView(:openPage, :openCode, :openSource) = widget;
        if (page != null && openPage != null) return openPage(page);
        if (code != null && openCode != null) return openCode(code);
        if (source != null && openSource != null) {
          return openSource(source.source, source.list, source.tab);
        }
        if (ChatCodeScope.of(context)?.tookLink?.call(url) ?? false) return;
        unawaited(Links.open(url));
      };
    block.taps.add(tap);
    return tap;
  }

  Widget _selectionMenu(BuildContext context, SelectableRegionState region) {
    final selected = _selected;
    return AdaptiveTextSelectionToolbar.buttonItems(
      anchors: region.contextMenuAnchors,
      buttonItems: [
        ContextMenuButtonItem(
          type: .copy,
          onPressed: () {
            unawaited(Clipboard.setData(ClipboardData(text: selected)));
            region.hideToolbar();
          },
        ),
        ContextMenuButtonItem(
          type: .selectAll,
          onPressed: () => region.selectAll(.toolbar),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    _marks = FoundMarks(context);
    if (_marks.finding) _forget();
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent || _toolbar == null) {
          return .ignored;
        }
        if (event.logicalKey == .escape) {
          _dismissToolbar();
        } else if (event.logicalKey == .tab) {
          _focusingCite = true;
          _citeFocus.requestFocus();
          FocusManager.instance.applyFocusChangesIfNeeded();
          _focusingCite = false;
        } else {
          return .ignored;
        }
        return .handled;
      },
      child: SelectionArea(
        onSelectionChanged: (content) => _selectionChanged(content?.plainText),
        contextMenuBuilder: _selectionMenu,
        child: Column(
          key: _body,
          crossAxisAlignment: .stretch,
          children: _shown(context),
        ),
      ),
    );
  }

  List<Widget> _shown(BuildContext context) {
    final count = (_blocks.length / _sheet).ceil();
    if (_sheets.length > count) _sheets.length = count;
    for (var index = 0; index < count; index++) {
      final blocks = [
        for (final block in _blocks.skip(index * _sheet).take(_sheet))
          block.widget ?? _built(context, block),
      ];
      if (index == _sheets.length) {
        _sheets.add(_Sheet(blocks));
      } else if (!listEquals(_sheets[index].blocks, blocks)) {
        _sheets[index] = _Sheet(blocks);
      }
    }
    return [..._sheets];
  }

  Widget _built(BuildContext context, _Block block) {
    block.forget();
    final item = block.item;
    final ws = context.ws;
    Widget line() => _line(context, block);
    if (item.kind == .image && !_onWeb(item.source ?? '')) {
      return _picture(ws, block);
    }
    final embed = item.kind == .paragraph ? _embedOf(item.paragraph) : null;
    if (embed != null) return embed(line());
    return block.widget = switch (item.kind) {
      .paragraph => line(),
      .code => _code(ws, item),
      .image => _pictureText(ws, block, web: true),
      .table => _table(ws, item.text),
      .math => _framed(
        ws,
        LatexView(
          item.text,
          instead: (problem) => switch (problem) {
            LatexProblem(tooLarge: true) => LatexSource(
              item.text,
              problem: problem,
            ),
            _ => Text(item.text),
          },
        ),
      ),
    };
  }

  Widget _picture(WsPalette ws, _Block block) {
    final build = widget.picture;
    if (build == null) return _pictureText(ws, block, web: false);
    return Padding(
      padding: const .symmetric(vertical: WsMetrics.space2),
      child: Align(
        alignment: .centerLeft,
        child: build(_pictures, block.pictures - 1),
      ),
    );
  }

  Widget _pictureText(WsPalette ws, _Block block, {required bool web}) {
    final BridgePasted(:text, source: from) = block.item;
    final source = from ?? '';
    return Padding(
      padding: const .symmetric(vertical: WsMetrics.space2),
      child: _marks.text(
        TextSpan(
          text: text.isEmpty ? source : text,
          style: TextStyle(color: web ? ws.accent : ws.text),
          recognizer: web ? _open(block, source) : null,
        ),
      ),
    );
  }

  Widget _table(WsPalette ws, String text) {
    final rows = _tableRows(text);
    final table = Table(
      border: .all(color: ws.border),
      defaultColumnWidth: const IntrinsicColumnWidth(),
      children: [
        for (final (index, row) in rows.indexed)
          TableRow(
            children: [
              for (final cell in row)
                Padding(
                  padding: const .all(WsMetrics.space2),
                  child: _marks.text(
                    TextSpan(text: cell),
                    style: TextStyle(
                      fontWeight: index == 0
                          ? WsMetrics.fwSemibold
                          : WsMetrics.fwRegular,
                    ),
                  ),
                ),
            ],
          ),
      ],
    );
    return Padding(
      padding: const .symmetric(vertical: WsMetrics.space2),
      child: widget.chat
          ? ChatTable(rows: rows, table: table)
          : SingleChildScrollView(scrollDirection: .horizontal, child: table),
    );
  }

  Widget _code(WsPalette ws, BridgePasted item) {
    final code = _marks.text(
      highlight(context, item.text, language: item.language),
      style: const TextStyle(
        fontFamilyFallback: WsMetrics.fontMono,
        fontSize: WsMetrics.fsCompact,
      ),
    );
    if (!widget.chat) return _framed(ws, code);
    if (item.language == 'mermaid' &&
        item.closed &&
        item.text.trim().isNotEmpty) {
      return ChatDiagram(
        source: item.text,
        found: _marks.reveals(code),
        framed: (code) => _framed(ws, code),
        child: code,
      );
    }
    return _framed(
      ws,
      ChatCode(
        code: item.text,
        language: item.language,
        runnable: widget.runnable && item.closed,
        child: code,
      ),
    );
  }

  Widget _framed(WsPalette ws, Widget child) => Container(
    margin: const .symmetric(vertical: WsMetrics.space2),
    padding: const .all(WsMetrics.space3),
    decoration: roundedBox(ws.subtle),
    child: child,
  );

  Widget _line(BuildContext context, _Block block) {
    final paragraph = block.item.paragraph;
    final ws = context.ws;
    final done = paragraph.style == .done;
    final base = paragraphStyle(context, paragraph.style);
    Widget text = _marks.text(
      TextSpan(
        style: base,
        children: [
          for (final run in paragraph.runs)
            TextSpan(
              text: run.text,
              style: markedStyle(
                base,
                {for (final mark in run.marks) mark.kind: mark},
                ws,
                context.look,
              ),
              recognizer: _open(block, _url(run)),
            ),
        ],
      ),
    );
    Widget marker(Widget child) => SizedBox(width: 24, child: child);
    text = switch (paragraph.style) {
      .bullet || .numbered => Row(
        crossAxisAlignment: .start,
        children: [
          marker(Text(block.marker, style: base)),
          Expanded(child: text),
        ],
      ),
      .todo || .done => Row(
        crossAxisAlignment: .start,
        children: [
          marker(
            _box(
              Icon(
                done ? LucideIcons.squareCheck : LucideIcons.square,
                size: 16,
                color: done ? ws.accent : ws.textMuted,
              ),
              block.task,
              done,
            ),
          ),
          Expanded(child: text),
        ],
      ),
      .quote => Container(
        padding: const .only(left: 14),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: ws.text, width: 3)),
        ),
        child: text,
      ),
      _ => text,
    };
    final _Block(:begins, :ends) = block;
    final padded = Padding(
      padding: paragraphPadding(
        paragraph.style,
        paragraph.indent,
        begins: begins,
        ends: ends,
      ),
      child: text,
    );
    return switch (paragraph.callout) {
      null => padded,
      BridgeCallout(:final kind) => CalloutPart(
        kind: kind,
        begins: begins,
        ends: ends,
        child: padded,
      ),
    };
  }

  Widget _box(Widget icon, int task, bool done) {
    final onTask = widget.onTask == null
        ? null
        : (int task, bool done) => widget.onTask?.call(task, done);
    return Semantics(
      checked: done,
      enabled: onTask != null,
      child: onTask == null
          ? icon
          : InkWell(
              key: ValueKey('task $task'),
              onTap: () => onTask(task, !done),
              child: icon,
            ),
    );
  }

  Widget Function(Widget link)? _embedOf(BridgeParagraph paragraph) {
    final embed = widget.embed;
    if (embed == null ||
        paragraph.style != .paragraph ||
        paragraph.callout != null ||
        paragraph.runs.length != 1) {
      return null;
    }
    final url = _url(paragraph.runs.single);
    final reference = url == null ? null : liquidReference(url);
    final block = reference?.block;
    if (reference == null || block == null) return null;
    return (link) => embed(reference.page, block, link);
  }

  static String? _url(BridgeRun run) =>
      run.marks.where((mark) => mark.kind == .link).firstOrNull?.url;
}

class const _Sheet(final List<Widget> blocks) extends StatefulWidget {
  @override
  State<_Sheet> createState() => _SheetState();
}

class _SheetState() extends State<_Sheet> {
  final _selected = StaticSelectionContainerDelegate();

  @override
  void dispose() {
    _selected.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: SelectionContainer(
      delegate: _selected,
      child: Column(crossAxisAlignment: .stretch, children: widget.blocks),
    ),
  );
}

class const _CiteToolbar({
  required final Offset anchor,
  required final bool tooLong,
  required final FocusNode focus,
  required final VoidCallback onCite,
  required final VoidCallback? onAskAside,
  required final VoidCallback onDismiss,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Positioned(
    left: anchor.dx,
    top: anchor.dy - WsMetrics.space6,
    child: Focus(
      canRequestFocus: false,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent || event.logicalKey != .escape) {
          return .ignored;
        }
        onDismiss();
        return .handled;
      },
      child: FloatingPanel(
        padding: const .all(WsMetrics.space1),
        child: Row(
          mainAxisSize: .min,
          children: [
            GhostButton(
              label: tooLong ? 'Shorten selection' : 'Cite',
              icon: LucideIcons.textQuote,
              focusNode: focus,
              onPressed: tooLong ? () {} : onCite,
            ),
            if (onAskAside case final ask? when !tooLong)
              GhostButton(
                label: 'Ask in side chat',
                icon: LucideIcons.messagesSquare,
                onPressed: ask,
              ),
          ],
        ),
      ),
    ),
  );
}
