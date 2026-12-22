import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../found_text.dart';
import '../highlight.dart';
import '../session/assistant_citation.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../controls.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_paragraph.dart';

abstract final class ChatMarkdown {
  static List<BridgePasted> Function(String text) read = (text) =>
      chatMarkdown(text: text);
  static List<int> Function(String text) tasks = (text) =>
      chatMarkdownTasks(text: text);
}

List<List<String>> _tableRows(String text) => [
  for (final line in text.split('\n')) line.split('\t'),
];

List<String> _listMarkers(List<BridgePasted> blocks) {
  final numbers = <int>[];
  return [
    for (final block in blocks)
      block.kind == BridgePastedKind.paragraph
          ? _markerOf(block.paragraph, numbers)
          : '',
  ];
}

String _markerOf(BridgeParagraph paragraph, List<int> numbers) {
  final level = paragraph.indent;
  if (paragraph.style != BridgeTextStyle.numbered) {
    if (numbers.length > level) numbers.length = level;
    return paragraph.style == BridgeTextStyle.bullet ? '•' : '';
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

class MarkdownView extends StatefulWidget {
  const MarkdownView({
    super.key,
    required this.text,
    this.chat = false,
    this.onTask,
    this.embed,
    this.openPage,
    this.openCode,
    this.openSource,
    this.onCite,
    this.askAside,
    this.picture,
  });

  final String text;

  final ValueChanged<String>? onCite;

  final ValueGetter<ValueChanged<String>?>? askAside;

  final Widget Function(String page, String block, Widget link)? embed;

  final void Function(String page)? openPage;

  final ValueChanged<String>? openCode;

  final OpenSourceTab? openSource;

  final bool chat;

  final Widget Function(List<MarkdownPicture> pictures, int index)? picture;

  final void Function(int task, bool done)? onTask;

  @override
  State<MarkdownView> createState() => _MarkdownViewState();
}

class _MarkdownViewState extends State<MarkdownView> {
  final _taps = <TapGestureRecognizer>[];
  final _body = GlobalKey();
  final _citeFocus = FocusNode(debugLabel: 'Cite toolbar');
  OverlayEntry? _toolbar;
  var _selected = '';
  var _anchor = Offset.zero;
  var _focusingCite = false;
  late FoundMarks _marks;

  @override
  void dispose() {
    _dismissToolbar();
    _citeFocus.dispose();
    _drop();
    super.dispose();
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

  void _drop() {
    for (final tap in _taps) {
      tap.dispose();
    }
    _taps.clear();
  }

  TapGestureRecognizer? _open(String? url) {
    if (url == null) return null;
    final page = liquidReference(url)?.page;
    final code = codeReference(url);
    final source = sourceReference(url);
    final openPage = widget.openPage;
    final openCode = widget.openCode;
    final openSource = widget.openSource;
    final tap = TapGestureRecognizer()
      ..onTap = () {
        if (page != null && openPage != null) return openPage(page);
        if (code != null && openCode != null) return openCode(code);
        if (source != null && openSource != null) {
          return openSource(source.source, source.list, source.tab);
        }
        unawaited(Links.browse(url));
      };
    _taps.add(tap);
    return tap;
  }

  Widget _selectionMenu(BuildContext context, SelectableRegionState region) {
    final selected = _selected;
    return AdaptiveTextSelectionToolbar.buttonItems(
      anchors: region.contextMenuAnchors,
      buttonItems: [
        ContextMenuButtonItem(
          type: ContextMenuButtonType.copy,
          onPressed: () {
            unawaited(Clipboard.setData(ClipboardData(text: selected)));
            region.hideToolbar();
          },
        ),
        ContextMenuButtonItem(
          type: ContextMenuButtonType.selectAll,
          onPressed: () => region.selectAll(SelectionChangedCause.toolbar),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    _drop();
    _marks = FoundMarks(context);
    final ws = context.ws;
    final items = widget.chat
        ? ChatMarkdown.read(widget.text)
        : SectionMarkdown.read(widget.text, true);
    final markers = _listMarkers(items);
    final pictures = <MarkdownPicture>[
      for (final item in items)
        if (item.kind == BridgePastedKind.image && !_onWeb(item.source ?? ''))
          (source: item.source ?? '', name: item.text),
    ];

    var task = 0;
    var picture = 0;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent || _toolbar == null) {
          return KeyEventResult.ignored;
        }
        if (event.logicalKey == LogicalKeyboardKey.escape) {
          _dismissToolbar();
        } else if (event.logicalKey == LogicalKeyboardKey.tab) {
          _focusingCite = true;
          _citeFocus.requestFocus();
          FocusManager.instance.applyFocusChangesIfNeeded();
          _focusingCite = false;
        } else {
          return KeyEventResult.ignored;
        }
        return KeyEventResult.handled;
      },
      child: SelectionArea(
        onSelectionChanged: (content) => _selectionChanged(content?.plainText),
        contextMenuBuilder: _selectionMenu,
        child: Column(
          key: _body,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (index, item) in items.indexed)
              switch (item.kind) {
                BridgePastedKind.paragraph => _embedOr(
                  item.paragraph,
                  _line(
                    context,
                    item.paragraph,
                    markers[index],
                    switch (item.paragraph.style) {
                      BridgeTextStyle.todo || BridgeTextStyle.done => task++,
                      _ => task,
                    },
                  ),
                ),
                BridgePastedKind.code => _framed(
                  ws,
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (widget.chat)
                        Row(
                          children: [
                            Text(
                              item.language,
                              style: smallStyle(ws.textMuted),
                            ),
                            const Spacer(),
                            GhostButton(
                              label: 'Copy',
                              onPressed: () => unawaited(
                                Clipboard.setData(
                                  ClipboardData(text: item.text),
                                ),
                              ),
                            ),
                          ],
                        ),
                      _marks.text(
                        highlight(context, item.text, language: item.language),
                        style: const TextStyle(
                          fontFamilyFallback: WsMetrics.fontMono,
                          fontSize: WsMetrics.fsCompact,
                        ),
                      ),
                    ],
                  ),
                ),
                BridgePastedKind.image when _onWeb(item.source ?? '') =>
                  _pictureText(ws, item.source!, item.text, web: true),
                BridgePastedKind.image => _picture(ws, pictures, picture++),
                BridgePastedKind.table => _table(ws, item.text),
                BridgePastedKind.math => _framed(
                  ws,
                  Math.tex(item.text, onErrorFallback: (_) => Text(item.text)),
                ),
              },
          ],
        ),
      ),
    );
  }

  Widget _picture(WsPalette ws, List<MarkdownPicture> pictures, int index) {
    final build = widget.picture;
    final (:source, :name) = pictures[index];
    if (build == null) return _pictureText(ws, source, name, web: false);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: Align(
        alignment: Alignment.centerLeft,
        child: build(pictures, index),
      ),
    );
  }

  Widget _pictureText(
    WsPalette ws,
    String source,
    String name, {
    required bool web,
  }) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
    child: _marks.text(
      TextSpan(
        text: name.isEmpty ? source : name,
        style: TextStyle(color: web ? ws.accent : ws.text),
        recognizer: web ? _open(source) : null,
      ),
    ),
  );

  Widget _table(WsPalette ws, String text) {
    final rows = _tableRows(text);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Table(
          border: TableBorder.all(color: ws.border),
          defaultColumnWidth: const IntrinsicColumnWidth(),
          children: [
            for (final (index, row) in rows.indexed)
              TableRow(
                children: [
                  for (final cell in row)
                    Padding(
                      padding: const EdgeInsets.all(WsMetrics.space2),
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
        ),
      ),
    );
  }

  Widget _framed(WsPalette ws, Widget child) => Container(
    margin: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
    padding: const EdgeInsets.all(WsMetrics.space3),
    decoration: roundedBox(ws.subtle),
    child: child,
  );

  Widget _line(
    BuildContext context,
    BridgeParagraph paragraph,
    String label,
    int task,
  ) {
    final ws = context.ws;
    final (_, _, top) = paragraphMetrics(paragraph.style);
    final done = paragraph.style == BridgeTextStyle.done;
    final base = paragraphStyle(context, paragraph.style);
    Widget text = _marks.text(
      TextSpan(
        style: base,
        children: [
          for (final run in paragraph.runs)
            TextSpan(
              text: run.text,
              style: markedStyle(base, {
                for (final mark in run.marks) mark.kind: mark,
              }, ws),
              recognizer: _open(_url(run)),
            ),
        ],
      ),
    );
    Widget marker(Widget child) => SizedBox(width: 24, child: child);
    text = switch (paragraph.style) {
      BridgeTextStyle.bullet || BridgeTextStyle.numbered => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          marker(Text(label, style: base)),
          Expanded(child: text),
        ],
      ),
      BridgeTextStyle.todo || BridgeTextStyle.done => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          marker(
            _box(
              Icon(
                done ? LucideIcons.squareCheck : LucideIcons.square,
                size: 16,
                color: done ? ws.accent : ws.textMuted,
              ),
              task,
              done,
            ),
          ),
          Expanded(child: text),
        ],
      ),
      BridgeTextStyle.quote => Container(
        padding: const EdgeInsets.only(left: 14),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: ws.text, width: 3)),
        ),
        child: text,
      ),
      _ => text,
    };
    return Padding(
      padding: EdgeInsets.only(
        top: top,
        bottom: WsMetrics.space1,
        left: 24.0 * paragraph.indent,
      ),
      child: text,
    );
  }

  Widget _box(Widget icon, int task, bool done) {
    final onTask = widget.onTask;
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

  Widget _embedOr(BridgeParagraph paragraph, Widget link) {
    final embed = widget.embed;
    if (embed == null ||
        paragraph.style != BridgeTextStyle.paragraph ||
        paragraph.runs.length != 1) {
      return link;
    }
    final url = _url(paragraph.runs.single);
    final reference = url == null ? null : liquidReference(url);
    final block = reference?.block;
    if (reference == null || block == null) return link;
    return embed(reference.page, block, link);
  }

  static String? _url(BridgeRun run) => run.marks
      .where((mark) => mark.kind == BridgeMarkKind.link)
      .firstOrNull
      ?.url;
}

class _CiteToolbar extends StatelessWidget {
  const _CiteToolbar({
    required this.anchor,
    required this.tooLong,
    required this.focus,
    required this.onCite,
    required this.onAskAside,
    required this.onDismiss,
  });

  final Offset anchor;
  final bool tooLong;
  final FocusNode focus;
  final VoidCallback onCite;
  final VoidCallback? onAskAside;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) => Positioned(
    left: anchor.dx,
    top: anchor.dy - WsMetrics.space6,
    child: Focus(
      canRequestFocus: false,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.escape) {
          return KeyEventResult.ignored;
        }
        onDismiss();
        return KeyEventResult.handled;
      },
      child: FloatingPanel(
        padding: const EdgeInsets.all(WsMetrics.space1),
        child: Row(
          mainAxisSize: MainAxisSize.min,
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
