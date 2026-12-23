import 'package:flutter/material.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../../editing/line_field.dart';
import '../../editing/line_look.dart';
import '../../editing/line_list.dart';
import '../../editing/lines.dart';
import '../../editing/prose_direction.dart';
import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';
import '../../theme/icons.dart';
import '../../theme/look.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../inline_math.dart';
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

class SectionLook {
  SectionLook(this.model, {required this.onDone, required this.onFold});

  final SectionModel model;
  final ValueChanged<int> onDone;
  final ValueChanged<int> onFold;
  late BuildContext _context;
  Pos? _caret;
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
    required Pos? caret,
    required bool inside,
    required String? placeholder,
  }) {
    _context = context;
    _caret = caret;
    _inside = inside;
    _placeholder = placeholder;
    if (_chips.length > 500) _chips.clear();
  }

  TextStyle _base(BridgeTextStyle style) => _bases[style] ??= paragraphStyle(
    _context,
    style,
  ).copyWith(leadingDistribution: TextLeadingDistribution.even);

  LineLook of(int line, Lines lines) {
    if (line >= model.paras.length) return const LineLook();
    if (model.hidden[line]) return const LineLook(caret: false, frame: _gone);
    final para = model.paras[line];
    final (_, _, top) = paragraphMetrics(para.style);
    return LineLook(
      pieces: _pieces(line, para),
      style: _base(para.style),
      direction: proseDirection(para.text),
      padding: EdgeInsets.only(
        top: top,
        bottom: WsMetrics.space1,
        left: 24.0 * para.indent,
      ),
      frame: _frame(line, para.style),
    );
  }

  static Widget _gone(Widget text) => const SizedBox.shrink();

  List<LinePiece> _pieces(int line, Para para) {
    final text = para.text;
    final base = _base(para.style);
    final faint = base.copyWith(
      color: _context.ws.textFaint,
      fontWeight: WsMetrics.fwRegular,
      decoration: TextDecoration.none,
    );
    if (text.isEmpty) {
      return [
        if (_placeholder case final hint? when model.paras.length == 1)
          LinePiece.drawn(hint, faint),
      ];
    }
    final caret = _caret?.para == line ? _caret!.offset : null;
    bool touched(int start, int end) =>
        caret != null && start <= caret && caret <= end;
    final closers = <int, List<LinePiece>>{};
    final openers = <int, List<LinePiece>>{};
    for (final MapEntry(key: kind, value: mark) in delimiters.entries) {
      for (final (mark: _, :start, :end) in para.spansOf(kind)) {
        if (!touched(start, end)) continue;
        (openers[start] ??= []).add(LinePiece.drawn(mark, faint));
        (closers[end] ??= []).insert(
          0,
          LinePiece.drawn(mark, faint, passed: !_inside),
        );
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
        pieces.add(LinePiece.chip(0, _linkIcon(run, base), tag: run));
      }
      if (math[from] case final match?) {
        pieces.add(LinePiece.chip(match.end - from, _formula(match, base)));
        from = match.end;
        continue;
      }
      final marks = para.marksAt(from);
      if (marks[BridgeMarkKind.value] case final value?) {
        for (; from < cut; from++) {
          pieces.add(
            LinePiece.chip(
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
      padding: const EdgeInsets.only(right: 2),
      child: Icon(
        page ? LucideIcons.fileText : LucideIcons.link,
        size: base.fontSize! * 0.85,
        color: _context.ws.accent,
      ),
    );
  }

  Widget _formula(RegExpMatch match, TextStyle base) =>
      _chips[(match[0], base)] ??= Math.tex(
        match[1]!,
        mathStyle: MathStyle.text,
        textStyle: base,
        onErrorFallback: (_) => Text(match[0]!, style: base),
      );

  Widget _value(BridgeMark value, Marks marks, TextStyle base) {
    final style = markedStyle(base, marks, _context.ws, _context.look);
    return _chips[(value.shown, style)] ??= Text(
      value.shown ?? '',
      style: style,
    );
  }

  Widget Function(Widget text)? _frame(int line, BridgeTextStyle style) =>
      switch (style) {
        BridgeTextStyle.bullet => _marked(style, '•'),
        BridgeTextStyle.numbered => _marked(style, '${model.numbers[line]}.'),
        BridgeTextStyle.toggle => _marked(style, '▾', onTap: onFold),
        BridgeTextStyle.folded => _marked(style, '▸', onTap: onFold),
        BridgeTextStyle.todo ||
        BridgeTextStyle.done => _frames[style] ??= (text) => _Marked(
          mark: _Tapped(onTap: onDone, child: _Box(style)),
          child: text,
        ),
        BridgeTextStyle.quote => _quote,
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
      padding: const EdgeInsets.only(left: 14),
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: context.ws.text, width: 3)),
      ),
      child: text,
    ),
  );
}

class _Marked extends StatelessWidget {
  const _Marked({required this.mark, required this.child});

  final Widget mark;
  final Widget child;

  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SizedBox(
        width: 24,
        height: WsMetrics.lhProse,
        child: Align(alignment: Alignment.centerLeft, child: mark),
      ),
      Expanded(child: child),
    ],
  );
}

class _Tapped extends StatelessWidget {
  const _Tapped({required this.onTap, required this.child});

  final ValueChanged<int> onTap;
  final Widget child;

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

class _Box extends StatelessWidget {
  const _Box(this.style);

  final BridgeTextStyle style;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final done = style == BridgeTextStyle.done;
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
