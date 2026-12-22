import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';
import '../../theme/icons.dart';
import '../../theme/look.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../inline_math.dart';
import 'section_editor.dart';
import 'section_links.dart';
import 'section_model.dart';

(double, double, double) paragraphMetrics(BridgeTextStyle style) =>
    switch (style) {
      BridgeTextStyle.heading1 => (
        WsMetrics.fsH1,
        WsMetrics.lhH1,
        WsMetrics.space5,
      ),
      BridgeTextStyle.heading2 => (
        WsMetrics.fsH2,
        WsMetrics.lhH2,
        WsMetrics.space4,
      ),
      BridgeTextStyle.heading3 => (
        WsMetrics.fsH3,
        WsMetrics.lhH3,
        WsMetrics.space3,
      ),
      _ => (WsMetrics.fsProse, WsMetrics.lhProse, 0.0),
    };

TextStyle paragraphStyle(BuildContext context, BridgeTextStyle style) {
  final type = Theme.of(context).textTheme;
  final ws = context.ws;
  final done = style == BridgeTextStyle.done;
  return (switch (style) {
    BridgeTextStyle.heading1 => type.headlineSmall!,
    BridgeTextStyle.heading2 => type.titleLarge!,
    BridgeTextStyle.heading3 => type.titleMedium!,
    _ => type.bodyLarge!,
  }).copyWith(
    color: done ? ws.textFaint : ws.text,
    decoration: done ? TextDecoration.lineThrough : null,
  );
}

TextStyle markedStyle(
  TextStyle base,
  Map<BridgeMarkKind, BridgeMark> marks,
  WsPalette ws,
  Look look,
) => base.copyWith(
  fontWeight: marks.containsKey(BridgeMarkKind.bold)
      ? WsMetrics.fwSemibold
      : null,
  fontStyle: marks.containsKey(BridgeMarkKind.italic) ? FontStyle.italic : null,
  decoration: TextDecoration.combine([
    if (base.decoration != null) base.decoration!,
    if (marks.containsKey(BridgeMarkKind.strike)) TextDecoration.lineThrough,
  ]),
  color:
      marks.containsKey(BridgeMarkKind.link) ||
          marks.containsKey(BridgeMarkKind.value)
      ? ws.accent
      : null,
  fontFamilyFallback: marks.containsKey(BridgeMarkKind.code)
      ? look.codeFonts
      : null,
  backgroundColor: marks.containsKey(BridgeMarkKind.code)
      ? ws.subtle
      : marks.containsKey(BridgeMarkKind.value)
      ? ws.accentSubtle
      : null,
);

class ParagraphView extends StatefulWidget {
  const ParagraphView({
    super.key,
    required this.index,
    required this.para,
    required this.editor,
  });

  final int index;
  final Para para;
  final SectionEditorState editor;

  @override
  State<ParagraphView> createState() => ParagraphViewState();
}

class ParagraphViewState extends State<ParagraphView> {
  final _text = GlobalKey();
  List<(int, int, bool)> _shown = const [];

  RenderParagraph? get renderParagraph {
    final found = _text.currentContext?.findRenderObject();
    return found is RenderParagraph && found.hasSize ? found : null;
  }

  @override
  void initState() {
    super.initState();
    widget.editor.views[widget.index] = this;
  }

  @override
  void didUpdateWidget(ParagraphView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.editor.views[oldWidget.index] == this) {
      widget.editor.views.remove(oldWidget.index);
    }
    widget.editor.views[widget.index] = this;
  }

  @override
  void dispose() {
    if (widget.editor.views[widget.index] == this) {
      widget.editor.views.remove(widget.index);
    }
    super.dispose();
  }

  int toRendered(int offset, bool inside) {
    var rendered = offset;
    for (final (at, length, closes) in _shown) {
      if (at < offset || (at == offset && closes && !inside)) {
        rendered += length;
      }
    }
    return rendered;
  }

  (int, bool) toModel(int rendered) {
    var shift = 0;
    final length = widget.para.text.length;
    for (final (at, size, closes) in _shown) {
      final start = at + shift;
      if (rendered <= start) break;
      if (rendered < start + size) {
        return (at, closes ? rendered - start < size / 2 : false);
      }
      if (rendered == start + size && closes) return (at, false);
      shift += size;
    }
    return ((rendered - shift).clamp(0, length), true);
  }

  Rect caretRect(int rendered) {
    final paragraph = renderParagraph!;
    final position = TextPosition(offset: rendered);
    final line = paragraph.getFullHeightForCaret(position);
    final at = paragraph.getOffsetForCaret(
      position,
      Rect.fromLTWH(0, 0, 2, line),
    );
    final size = paragraphMetrics(widget.para.style).$1;
    return Rect.fromLTWH(at.dx, at.dy + (line - size) / 2, 2, size);
  }

  int get number {
    final paras = widget.editor.model.paras;
    final level = widget.para.indent;
    var number = 1;
    for (var index = widget.index - 1; index >= 0; index--) {
      final above = paras[index];
      if (above.indent > level) continue;
      if (above.indent < level || above.style != BridgeTextStyle.numbered) {
        break;
      }
      number++;
    }
    return number;
  }

  TextSpan _span(TextStyle base, TextStyle faint, WsPalette ws) {
    final editor = widget.editor;
    final para = widget.para;
    final caret = editor.caret;
    final mine =
        caret.para == widget.index && editor.collapsed && editor.focus.hasFocus;
    final insert = <int, List<InlineSpan>>{};
    final shown = <(int, int, bool)>[];
    final composing = editor.composing;
    final math = {
      if (composing == null || composing.para != widget.index)
        for (final match in inlineMath.allMatches(para.text))
          if (!(mine &&
              match.start <= caret.offset &&
              caret.offset <= match.end))
            match.start: match,
    };
    if (composing != null && composing.para == widget.index) {
      insert
          .putIfAbsent(composing.at, () => [])
          .add(
            TextSpan(
              text: composing.text,
              style: base.copyWith(decoration: TextDecoration.underline),
            ),
          );
      shown.add((composing.at, composing.text.length, false));
    } else if (mine) {
      for (final MapEntry(key: kind, value: mark) in delimiters.entries) {
        for (final (start, end) in _runs(para, kind)) {
          if (start <= caret.offset && caret.offset <= end) {
            insert
                .putIfAbsent(start, () => [])
                .add(TextSpan(text: mark, style: faint));
            insert
                .putIfAbsent(end, () => [])
                .insert(0, TextSpan(text: mark, style: faint));
            shown.add((start, mark.length, false));
            shown.add((end, mark.length, true));
          }
        }
      }
    }
    final links = <int, LinkRun>{};
    for (var at = 0; at < para.text.length;) {
      final run = editor.linkAt((para: widget.index, offset: at));
      if (run == null) {
        at++;
        continue;
      }
      links[at] = run;
      if (composing == null || composing.para != widget.index) {
        insert
            .putIfAbsent(at, () => [])
            .add(
              WidgetSpan(
                alignment: PlaceholderAlignment.middle,
                child: Padding(
                  padding: const EdgeInsets.only(right: 2),
                  child: Icon(
                    run.url.startsWith(pageLink)
                        ? LucideIcons.fileText
                        : LucideIcons.link,
                    size: (base.fontSize ?? WsMetrics.fsProse) * 0.85,
                    color: ws.accent,
                  ),
                ),
              ),
            );
        shown.add((at, 1, false));
      }
      at = run.end;
    }
    shown.sort(
      (a, b) => a.$1 != b.$1 ? a.$1 - b.$1 : (a.$3 ? 0 : 1) - (b.$3 ? 0 : 1),
    );
    _shown = shown;
    final children = <InlineSpan>[];
    void put(int at) {
      children.addAll(insert[at] ?? const <InlineSpan>[]);
    }

    var offset = 0;
    while (offset < para.text.length) {
      put(offset);
      if (math[offset] case final match?) {
        children
          ..add(
            WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Math.tex(
                match[1]!,
                mathStyle: MathStyle.text,
                textStyle: base,
                onErrorFallback: (_) => Text(match[0]!, style: base),
              ),
            ),
          )
          ..add(
            TextSpan(
              text: para.text.substring(match.start + 1, match.end),
              style: base.copyWith(
                fontSize: hiddenSize,
                color: const Color(0x00000000),
                letterSpacing: 0,
                decoration: TextDecoration.none,
              ),
            ),
          );
        offset = match.end;
        continue;
      }
      final marks = para.marksAt(offset);
      if (marks[BridgeMarkKind.value] case final value?) {
        children.add(
          WidgetSpan(
            alignment: PlaceholderAlignment.baseline,
            baseline: TextBaseline.alphabetic,
            child: Text(
              value.shown ?? '',
              style: markedStyle(base, marks, ws, context.look),
            ),
          ),
        );
        offset++;
        continue;
      }
      final link = marks.containsKey(BridgeMarkKind.link)
          ? editor.linkAt((para: widget.index, offset: offset))
          : null;
      var end = offset + 1;
      while (end < para.text.length &&
          !insert.containsKey(end) &&
          !math.containsKey(end) &&
          _same(para.marksAt(end), marks)) {
        end++;
      }
      children.add(
        TextSpan(
          text: para.text.substring(offset, end),
          style: markedStyle(base, marks, ws, context.look),
          mouseCursor: link == null ? null : SystemMouseCursors.click,
          onEnter: link == null ? null : (_) => _hover(link),
          onExit: link == null ? null : (_) => editor.leaveLink(),
        ),
      );
      offset = end;
    }
    put(para.text.length);
    return TextSpan(style: base, children: children);
  }

  void _hover(LinkRun run) {
    final paragraph = renderParagraph;
    if (paragraph == null) return;
    final boxes = paragraph.getBoxesForSelection(
      TextSelection(
        baseOffset: toRendered(run.start, true),
        extentOffset: toRendered(run.end, true),
      ),
    );
    if (boxes.isEmpty) return;
    final rect = boxes
        .map((box) => box.toRect())
        .reduce((a, b) => a.expandToInclude(b));
    widget.editor.hoverLink(
      run,
      Rect.fromPoints(
        paragraph.localToGlobal(rect.topLeft),
        paragraph.localToGlobal(rect.bottomRight),
      ),
    );
  }

  LinkRun? linkAtPoint(Offset global) {
    final paragraph = renderParagraph;
    if (paragraph == null) return null;
    final local = paragraph.globalToLocal(global);
    final rendered = paragraph.getPositionForOffset(local).offset;
    for (final at in [rendered, rendered - 1]) {
      if (at < 0) continue;
      final boxes = paragraph.getBoxesForSelection(
        TextSelection(baseOffset: at, extentOffset: at + 1),
      );
      if (!boxes.any((box) => box.toRect().contains(local))) continue;
      final (offset, _) = toModel(at);
      return widget.editor.linkAt((para: widget.index, offset: offset));
    }
    return null;
  }

  static bool _same(
    Map<BridgeMarkKind, BridgeMark> a,
    Map<BridgeMarkKind, BridgeMark> b,
  ) => a.length == b.length && a.entries.every((e) => b[e.key] == e.value);

  static List<(int, int)> _runs(Para para, BridgeMarkKind kind) {
    final runs = <(int, int)>[];
    var start = -1;
    for (var offset = 0; offset <= para.text.length; offset++) {
      final has =
          offset < para.text.length && para.marksAt(offset).containsKey(kind);
      if (has && start < 0) start = offset;
      if (!has && start >= 0) {
        runs.add((start, offset));
        start = -1;
      }
    }
    return runs;
  }

  void _toggleDone() {
    final style = widget.para.style == BridgeTextStyle.done
        ? BridgeTextStyle.todo
        : BridgeTextStyle.done;
    widget.editor.model.restyle(widget.index, style);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.para.version,
      widget.editor.selection,
      widget.editor.inside,
      widget.editor.repaint,
    ]),
    builder: (context, _) {
      final ws = context.ws;
      final para = widget.para;
      final (size, line, top) = paragraphMetrics(para.style);
      final done = para.style == BridgeTextStyle.done;
      final base = paragraphStyle(
        context,
        para.style,
      ).copyWith(leadingDistribution: TextLeadingDistribution.even);
      final faint = base.copyWith(
        color: ws.textFaint,
        fontWeight: WsMetrics.fwRegular,
        decoration: TextDecoration.none,
      );
      final hint =
          widget.index == 0 &&
              para.text.isEmpty &&
              widget.editor.model.paras.length == 1 &&
              widget.editor.composing == null
          ? widget.editor.widget.placeholder
          : null;
      Widget text = CustomPaint(
        painter: _SelectionPainter(this, ws.selected),
        foregroundPainter: _CaretPainter(this, ws.accent),
        child: Stack(
          children: [
            if (hint != null) Text(hint, style: faint),
            RichText(key: _text, text: _span(base, faint, ws)),
          ],
        ),
      );
      text = Listener(
        onPointerDown: (event) =>
            widget.editor.down(event, linkAtPoint(event.position)),
        onPointerMove: widget.editor.drag,
        onPointerUp: widget.editor.up,
        behavior: HitTestBehavior.opaque,
        child: MouseRegion(cursor: SystemMouseCursors.text, child: text),
      );
      Widget marker(Widget child) => SizedBox(
        width: 24,
        height: line,
        child: Align(alignment: Alignment.centerLeft, child: child),
      );
      text = switch (para.style) {
        BridgeTextStyle.bullet => Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            marker(
              Text(
                '•',
                style: TextStyle(fontSize: size, color: ws.text),
              ),
            ),
            Expanded(child: text),
          ],
        ),
        BridgeTextStyle.numbered => Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            marker(
              Text(
                '$number.',
                style: TextStyle(fontSize: size, color: ws.text),
              ),
            ),
            Expanded(child: text),
          ],
        ),
        BridgeTextStyle.todo || BridgeTextStyle.done => Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            marker(
              Semantics(
                checked: done,
                label: 'Done',
                child: GestureDetector(
                  onTap: _toggleDone,
                  child: Container(
                    key: const Key('to-do'),
                    width: 16,
                    height: 16,
                    decoration: roundedBox(
                      done ? ws.accent : null,
                      border: done ? null : ws.borderStrong,
                    ),
                    child: done
                        ? Icon(LucideIcons.check, size: 12, color: ws.onAccent)
                        : null,
                  ),
                ),
              ),
            ),
            Expanded(child: text),
          ],
        ),
        BridgeTextStyle.toggle || BridgeTextStyle.folded => Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            marker(
              GestureDetector(
                onTap: () => widget.editor.toggleFold(widget.index),
                child: Text(
                  para.style == BridgeTextStyle.folded ? '▸' : '▾',
                  key: const Key('toggle'),
                  style: TextStyle(fontSize: size, color: ws.text),
                ),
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
      return _Height(
        para: para,
        child: Padding(
          padding: EdgeInsets.only(
            top: top,
            bottom: WsMetrics.space1,
            left: 24.0 * para.indent,
          ),
          child: text,
        ),
      );
    },
  );
}

class _Height extends SingleChildRenderObjectWidget {
  const _Height({required this.para, required super.child});

  final Para para;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderHeight(para);

  @override
  void updateRenderObject(BuildContext context, _RenderHeight renderObject) {
    renderObject.para = para;
  }
}

class _RenderHeight extends RenderProxyBox {
  _RenderHeight(this.para);

  Para para;

  @override
  void performLayout() {
    super.performLayout();
    para.height = size.height;
  }
}

class _SelectionPainter extends CustomPainter {
  _SelectionPainter(this.view, this.color);

  final ParagraphViewState view;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final editor = view.widget.editor;
    if (editor.collapsed) return;
    final paragraph = view.renderParagraph;
    if (paragraph == null) return;
    final (a, b) = editor.ordered;
    final index = view.widget.index;
    if (index < a.para || index > b.para) return;
    final from = view.toRendered(index == a.para ? a.offset : 0, true);
    final to = index == b.para
        ? view.toRendered(b.offset, true)
        : view.toRendered(view.widget.para.text.length, true);
    final paint = Paint()..color = color;
    final boxes = paragraph.getBoxesForSelection(
      TextSelection(baseOffset: from, extentOffset: to),
    );
    for (final box in boxes) {
      canvas.drawRect(box.toRect(), paint);
    }
    if (index != b.para) {
      final end = view.caretRect(to);
      canvas.drawRect(Rect.fromLTWH(end.left, end.top, 6, end.height), paint);
    }
  }

  @override
  bool shouldRepaint(_SelectionPainter old) => true;
}

class _CaretPainter extends CustomPainter {
  _CaretPainter(this.view, this.color);

  final ParagraphViewState view;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final editor = view.widget.editor;
    if (editor.caret.para != view.widget.index ||
        !editor.focus.hasFocus ||
        view.renderParagraph == null) {
      return;
    }
    final composing = editor.composing;
    final offset = composing != null && composing.para == view.widget.index
        ? composing.at + composing.text.length
        : view.toRendered(editor.caret.offset, editor.inside.value);
    canvas.drawRect(view.caretRect(offset), Paint()..color = color);
  }

  @override
  bool shouldRepaint(_CaretPainter old) => true;
}
