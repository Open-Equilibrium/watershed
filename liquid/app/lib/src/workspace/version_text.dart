import 'package:flutter/material.dart';

import '../diff/change_look.dart';
import '../diff/diff_model.dart';
import '../latex.dart';
import '../rust/api/section.dart';
import '../rust/api/versions.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'choice_anchor.dart';
import 'inline_math.dart';
import 'section/section_model.dart' show Marks;
import 'section/section_paragraph.dart';
import 'version_values.dart';

extension VersionKind on BridgeVersionChange {
  DiffKind get kind => switch (this) {
    .added => .added,
    .removed => .removed,
    _ => .context,
  };
}

List<InlineSpan> pieceSpans(
  BuildContext context,
  List<BridgePiece> pieces,
  TextStyle base, {
  bool marked = true,
}) => [
  for (final piece in pieces)
    ..._pieceSpans(context, piece, base, marked ? piece.change.kind : .context),
];

Iterable<InlineSpan> _pieceSpans(
  BuildContext context,
  BridgePiece piece,
  TextStyle base,
  DiffKind change,
) sync* {
  final look = changeLook(context.ws, change);
  final Marks marks = {for (final mark in piece.marks) mark.kind: mark};
  final style = markedStyle(base, marks, context.ws, context.look);
  if (marks[BridgeMarkKind.value] case final value?) {
    for (final _ in piece.text.runes) {
      yield WidgetSpan(
        alignment: .baseline,
        baseline: .alphabetic,
        child: _Value(value, changedStyle(look, style), look),
      );
    }
    return;
  }
  var from = 0;
  if (change == .context && !marks.containsKey(BridgeMarkKind.code)) {
    for (final match in inlineMath.allMatches(piece.text)) {
      if (match.start > from) {
        yield TextSpan(
          text: piece.text.substring(from, match.start),
          style: style,
        );
      }
      yield WidgetSpan(
        alignment: .middle,
        child: LatexView(
          match[1]!,
          mathStyle: .text,
          textStyle: base,
          instead: (_) => Text(match[0]!, style: base),
        ),
      );
      from = match.end;
    }
  }
  if (from < piece.text.length) {
    yield changedSpan(look, piece.text.substring(from), style);
  }
}

class const _Value(
  final BridgeMark mark,
  final TextStyle style,
  final ChangeLook look,
) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final shown = mark.shown ?? '';
    final result = shown.isEmpty ? '–' : shown;
    final text = Text(
      result,
      style: style,
      semanticsLabel: spokenChange(look, result),
    );
    final (values, formula) = (VersionValues.maybeOf(context), mark.formula);
    if (values == null || formula == null) return text;
    return QueryAnchor(
      height: null,
      menu: (_) => ValueCard(values: values, formula: formula, shown: shown),
      anchor: (toggle, _) => Tooltip(
        message:
            'Today’s result of ${values.nameOf(formula)}. '
            'Click for the result ${values.then}.',
        excludeFromSemantics: true,
        child: InkWell(onTap: toggle, child: text),
      ),
    );
  }
}

class const ChangeCaption(
  final String title,
  final Iterable<String> details, {
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(
            text: title,
            style: TextStyle(fontWeight: WsMetrics.fwSemibold, color: ws.text),
          ),
          for (final detail in details) TextSpan(text: ' · $detail'),
        ],
      ),
      style: captionStyle(ws.textMuted),
    );
  }
}

class const VersionParagraphView(
  final BridgeVersionParagraph paragraph, {
  super.key,
  required final int number,
  final bool marked = true,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeVersionParagraph(:style, :indent, :pieces, :formulas) =
        paragraph;
    final base = paragraphStyle(context, style);
    return Padding(
      padding: .only(left: 24.0 * indent),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          framedParagraph(
            style,
            Text.rich(
              TextSpan(
                children: pieceSpans(context, pieces, base, marked: marked),
              ),
              style: base,
            ),
            number: number,
          ),
          if (marked)
            for (final formula in formulas) _FormulaChanged(formula),
        ],
      ),
    );
  }
}

class const _FormulaChanged(final BridgeFormulaChange formula)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final values = VersionValues.maybeOf(context);
    final code = monoStyle(context).copyWith(fontSize: WsMetrics.fsSmall);
    InlineSpan named(String formula, DiffKind change) => changedSpan(
      changeLook(ws, change),
      values?.nameOf(formula) ?? formula,
      code,
    );
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(
            text: 'Formula changed',
            style: TextStyle(fontWeight: WsMetrics.fwSemibold, color: ws.text),
          ),
          const TextSpan(text: ' · '),
          named(formula.before, .removed),
          const TextSpan(text: ' '),
          named(formula.after, .added),
        ],
      ),
      style: captionStyle(ws.textMuted),
    );
  }
}
