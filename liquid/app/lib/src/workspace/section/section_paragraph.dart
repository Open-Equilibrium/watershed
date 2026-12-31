import 'package:flutter/material.dart';

import '../../diff/change_look.dart';
import '../../diff/diff_model.dart' show DiffKind;
import '../../editing/line_field.dart';
import '../../editing/line_look.dart';
import '../../editing/line_list.dart';
import '../../editing/lines.dart';
import '../../editing/prose_direction.dart';
import '../../latex.dart';
import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';
import '../../theme/icons.dart';
import '../../theme/look.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../inline_math.dart';
import 'callout.dart';
import 'section_links.dart';
import 'section_model.dart';

const delimiters = {
  BridgeMarkKind.bold: '**',
  BridgeMarkKind.italic: '*',
  BridgeMarkKind.strike: '~~',
  BridgeMarkKind.code: '`',
};

(double, double, double) paragraphMetrics(BridgeTextStyle style) =>
    switch (style) {
      .heading1 => (WsMetrics.fsH1, WsMetrics.lhH1, WsMetrics.space5),
      .heading2 => (WsMetrics.fsH2, WsMetrics.lhH2, WsMetrics.space4),
      .heading3 => (WsMetrics.fsH3, WsMetrics.lhH3, WsMetrics.space3),
      _ => (WsMetrics.fsProse, WsMetrics.lhProse, 0.0),
    };

EdgeInsets paragraphPadding(
  BridgeTextStyle style,
  int indent,
  CalloutEdges edges,
) {
  final (_, _, top) = paragraphMetrics(style);
  return .only(
    top: edges.begins ? 0 : top,
    bottom: edges.ends ? 0 : WsMetrics.space1,
    left: 24.0 * indent,
  );
}

TextStyle paragraphStyle(BuildContext context, BridgeTextStyle style) {
  final type = Theme.of(context).textTheme;
  final ws = context.ws;
  final done = style == .done;
  return (switch (style) {
    .heading1 => type.headlineSmall!,
    .heading2 => type.titleLarge!,
    .heading3 => type.titleMedium!,
    _ => type.bodyLarge!,
  }).copyWith(
    color: done ? ws.textFaint : ws.text,
    decoration: done ? .lineThrough : null,
  );
}

TextStyle markedStyle(
  TextStyle plain,
  Map<BridgeMarkKind, BridgeMark> marks,
  WsPalette ws,
  Look look,
) {
  final change = marks.containsKey(BridgeMarkKind.added)
      ? DiffKind.added
      : marks.containsKey(BridgeMarkKind.removed)
      ? DiffKind.removed
      : null;
  if (marks.containsKey(BridgeMarkKind.was)) {
    return plain.merge(smallStyle(ws.textMuted)).copyWith(decoration: .none);
  }
  final base = change == null
      ? plain
      : changedStyle(changeLook(ws, change), plain);
  return base.copyWith(
    fontWeight: marks.containsKey(BridgeMarkKind.bold)
        ? WsMetrics.fwSemibold
        : null,
    fontStyle: marks.containsKey(BridgeMarkKind.italic) ? .italic : null,
    decoration: .combine([
      if (base.decoration != null) base.decoration!,
      if (marks.containsKey(BridgeMarkKind.strike)) .lineThrough,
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
}

class SectionLook(
  final SectionModel model, {
  required final Pos? Function() caret,
  required final ValueChanged<int> onDone,
  final Widget Function(String, TextStyle)? mention,
  required final ValueChanged<int> onFold,
  required final void Function(int line, Offset below) onKind,
}) {
  late BuildContext _context;
  var _inside = true;
  String? _placeholder;
  final _bases = <BridgeTextStyle, TextStyle>{};
  final _frames = <Object, Widget Function(Widget text)>{};
  final _chips = <Object, Widget>{};

  void restyled() {
    _bases.clear();
    _frames.clear();
    _chips.clear();
  }

  void prepare(
    BuildContext context, {
    required bool inside,
    required String? placeholder,
  }) {
    _context = context;
    _inside = inside;
    _placeholder = placeholder;
    if (_chips.length > 500) _chips.clear();
  }

  TextStyle _base(BridgeTextStyle style) => _bases[style] ??= paragraphStyle(
    _context,
    style,
  ).copyWith(leadingDistribution: .even);

  LineLook of(int line, Lines lines) {
    if (line >= model.paras.length) return const LineLook();
    if (model.hidden[line]) return const LineLook(caret: false, frame: _gone);
    final para = model.paras[line];
    final frame = _frame(line, para.style);
    final edges = _edges(line);
    final padding = paragraphPadding(para.style, para.indent, edges);
    var outer = frame;
    if (para.callout case BridgeCallout(:final kind)) {
      final key = (kind, edges, padding, frame);
      outer = _frames[key] ??= (text) => CalloutPart(
        kind,
        edges,
        onKind: _chooseKind,
        child: Padding(padding: padding, child: frame?.call(text) ?? text),
      );
    }
    return LineLook(
      pieces: _pieces(line, para),
      style: _base(para.style),
      direction: proseDirection(para.text),
      padding: para.callout == null ? padding : .zero,
      frame: outer,
    );
  }

  LineBox? box(int line) {
    if (line >= model.paras.length || model.hidden[line]) return null;
    final para = model.paras[line];
    final edges = _edges(line);
    final padding = paragraphPadding(para.style, para.indent, edges);
    return (
      style: _base(para.style),
      padding: para.callout == null ? padding : padding + edges.insets,
    );
  }

  CalloutEdges _edges(int line) =>
      (begins: model.begins[line], ends: model.ends[line]);

  void _chooseKind(BuildContext context) {
    final box = context.findRenderObject()! as RenderBox;
    if (LineFieldState.lineOf(context) case (field: _, :final line)?) {
      onKind(line, box.localToGlobal(box.size.bottomLeft(.zero)));
    }
  }

  static Widget _gone(Widget text) => const SizedBox.shrink();

  List<LinePiece> _pieces(int line, Para para) {
    final text = para.text;
    final base = _base(para.style);
    final faint = base.copyWith(
      color: _context.ws.textFaint,
      fontWeight: WsMetrics.fwRegular,
      decoration: .none,
    );
    if (text.isEmpty) {
      return [
        if (_placeholder case final hint? when model.paras.length == 1)
          .drawn(hint, faint),
      ];
    }
    final caret = switch (this.caret()) {
      (:final para, :final offset) when para == line => offset,
      _ => null,
    };
    bool touched(int start, int end) =>
        caret != null && start <= caret && caret <= end;
    final closers = <int, List<LinePiece>>{};
    final openers = <int, List<LinePiece>>{};
    for (final MapEntry(key: kind, value: mark) in delimiters.entries) {
      for (final (mark: _, :start, :end) in para.spansOf(kind)) {
        if (!touched(start, end)) continue;
        (openers[start] ??= []).add(.drawn(mark, faint));
        (closers[end] ??= []).insert(0, .drawn(mark, faint, passed: !_inside));
      }
    }
    final links = {for (final link in model.linksOf(line)) link.start: link};
    final math = {
      for (final match in inlineMath.allMatches(text))
        if (!touched(match.start, match.end)) match.start: match,
    };
    if (para.marks.isEmpty && math.isEmpty) return const [];
    final cuts = {
      0,
      for (final span in para.marks) ...[span.start, span.end],
      for (final match in math.values) ...[match.start, match.end],
      text.length,
    }.toList()..sort();
    final pieces = <LinePiece>[];
    void edges(int at) {
      pieces
        ..addAll(closers[at] ?? const [])
        ..addAll(openers[at] ?? const []);
    }

    LinkRun? link;
    var from = 0;
    for (final cut in cuts) {
      if (cut <= from) continue;
      edges(from);
      if (links[from] case final run?) {
        link = run;
        pieces.add(.chip(0, _linkIcon(run, base), tag: run));
      }
      if (math[from] case final match?) {
        pieces.add(.chip(match.end - from, _formula(match, base)));
        from = match.end;
        continue;
      }
      final marks = para.marksAt(from);
      if (marks[BridgeMarkKind.mention]?.url case final target?
          when mention != null) {
        final style = markedStyle(base, marks, _context.ws, _context.look);
        final chip = _chips[(target, style)] ??= mention!(target, style);
        for (; from < cut; from++) {
          pieces.add(
            .chip(1, chip, tag: (para: line, offset: from), baseline: true),
          );
        }
        continue;
      }
      if (marks[BridgeMarkKind.value] case final value?) {
        for (; from < cut; from++) {
          pieces.add(
            .chip(
              1,
              _value(value, marks, base),
              tag: model.valueAt((para: line, offset: from)),
              baseline: true,
            ),
          );
        }
        continue;
      }
      pieces.add(
        marks.isEmpty
            ? LinePiece(cut - from)
            : LinePiece(
                cut - from,
                markedStyle(base, marks, _context.ws, _context.look),
                link != null && from < link.end ? link : null,
              ),
      );
      from = cut;
    }
    edges(from);
    return pieces;
  }

  Widget _linkIcon(LinkRun run, TextStyle base) {
    final page = run.url.startsWith(pageLink);
    return _chips[(page, base)] ??= Padding(
      padding: const .only(right: 2),
      child: Icon(
        page ? LucideIcons.fileText : LucideIcons.link,
        size: base.fontSize! * 0.85,
        color: _context.ws.accent,
      ),
    );
  }

  Widget _formula(RegExpMatch match, TextStyle base) =>
      _chips[(match[0], base)] ??= LatexView(
        match[1]!,
        mathStyle: .text,
        textStyle: base,
        instead: (problem) {
          final source = Text(match[0]!, style: base);
          if (problem case LatexProblem(tooLarge: true, :final message)) {
            return Tooltip(message: message, child: source);
          }
          return source;
        },
      );

  Widget _value(BridgeMark value, Marks marks, TextStyle base) {
    final style = markedStyle(base, marks, _context.ws, _context.look);
    final shown = value.shown ?? '';
    return _chips[(shown, style)] ??= shown.isEmpty
        ? Tooltip(
            message: value.problem ?? '',
            excludeFromSemantics: true,
            child: Text('–', semanticsLabel: value.problem, style: style),
          )
        : Text(shown, style: style);
  }

  Widget Function(Widget text)? _frame(int line, BridgeTextStyle style) =>
      switch (style) {
        .bullet => _marked(style, '•'),
        .numbered => _marked(style, '${model.numbers[line]}.'),
        .toggle => _marked(style, '▾', onTap: onFold),
        .folded => _marked(style, '▸', onTap: onFold),
        .todo || .done => _frames[style] ??= (text) => _Marked(
          mark: _Tapped(onTap: onDone, child: _Box(style)),
          child: text,
        ),
        .quote => _quote,
        _ => null,
      };

  Widget Function(Widget text) _marked(
    BridgeTextStyle style,
    String mark, {
    ValueChanged<int>? onTap,
  }) => _frames[(style, mark)] ??= (text) {
    final shown = Text(
      mark,
      key: onTap == null ? null : const Key('toggle'),
      style: TextStyle(fontSize: WsMetrics.fsProse, color: _context.ws.text),
    );
    return _Marked(
      mark: onTap == null ? shown : _Tapped(onTap: onTap, child: shown),
      child: text,
    );
  };

  static Widget _quote(Widget text) => Builder(
    builder: (context) => Container(
      padding: const .only(left: 14),
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: context.ws.text, width: 3)),
      ),
      child: text,
    ),
  );
}

class const _Marked({required final Widget mark, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: .start,
    children: [
      SizedBox(
        width: 24,
        height: WsMetrics.lhProse,
        child: Align(alignment: .centerLeft, child: mark),
      ),
      Expanded(child: child),
    ],
  );
}

class const _Tapped({
  required final ValueChanged<int> onTap,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LineSolid(
    child: GestureDetector(
      onTap: () {
        if (LineFieldState.lineOf(context) case (field: _, :final line)?) {
          onTap(line);
        }
      },
      child: child,
    ),
  );
}

class const _Box(final BridgeTextStyle style) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final done = style == .done;
    return Semantics(
      checked: done,
      label: 'Done',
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
    );
  }
}
