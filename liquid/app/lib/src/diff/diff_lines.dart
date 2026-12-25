import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../highlight.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'change_look.dart';
import 'diff_model.dart';
import 'review_comments.dart';

({Color? background, Widget number, Widget sign}) _lineParts(
  BuildContext context,
  DiffLine line,
  int? value,
) {
  final ws = context.ws;
  final ChangeLook(:fill, :strong, :sign) = changeLook(ws, line.kind);
  final plain = line.kind == .hunk ? ws.subtle : null;
  return (
    background: fill ?? plain,
    number: Container(
      width: 44,
      color: strong ?? plain,
      padding: const .only(right: WsMetrics.space4),
      alignment: .centerRight,
      child: Text(
        value?.toString() ?? '',
        style: smallStyle(ws.textMuted).tabular,
      ),
    ),
    sign: ExcludeSemantics(
      child: SizedBox(
        width: 20,
        child: Text(
          sign,
          textAlign: .center,
          style: TextStyle(color: line.kind == .added ? ws.success : ws.danger),
        ),
      ),
    ),
  );
}

Widget _code(
  BuildContext context,
  DiffLine line, {
  String language = '',
  bool wrap = false,
}) {
  final faint = context.ws.textFaint;
  if (line.kind == .hunk) {
    return Text(
      line.text,
      style: monoStyle(
        context,
        color: faint,
      ).copyWith(fontSize: WsMetrics.fsSmall),
    );
  }
  final (:text, :cut) = shownText(line.text);
  final crlf = !cut && text.endsWith('\r');
  final end = cut
      ? '…'
      : crlf
      ? '␍'
      : null;
  final shown = highlight(
    context,
    crlf ? text.substring(0, text.length - 1) : text,
    language: language,
  );
  return Text.rich(
    end == null
        ? shown
        : TextSpan(
            style: shown.style,
            children: [
              ...?shown.children,
              TextSpan(
                text: end,
                style: TextStyle(color: faint),
              ),
            ],
          ),
    semanticsLabel: spokenChange(changeLook(context.ws, line.kind), text),
    maxLines: wrap ? null : 1,
    overflow: .clip,
    softWrap: wrap,
  );
}

class const UnifiedLineRow({
  super.key,
  required final DiffLine line,
  final String language = '',
  final bool wrap = false,
  final bool numbers = true,
  final bool selected = false,
  final VoidCallback? onComment,
}) extends StatelessWidget {
  static const height = 22.0;

  static double heightIn(BuildContext context) {
    final style = monoStyle(context);
    return math.max(
      height,
      MediaQuery.textScalerOf(context).scale(style.fontSize!) * style.height!,
    );
  }

  static const gutter = 44.0 + 44.0 + 20.0;

  static const side = 44.0 + 20.0;

  @override
  Widget build(BuildContext context) {
    final old = _lineParts(context, line, line.oldNumber);
    final now = _lineParts(context, line, line.newNumber);
    return Container(
      color: selected ? context.ws.accentSubtle : old.background,
      child: Row(
        children: [
          if (numbers)
            _commentTarget(
              line,
              Row(children: [old.number, now.number]),
              onComment,
            ),
          old.sign,
          Expanded(
            child: _code(context, line, language: language, wrap: wrap),
          ),
        ],
      ),
    );
  }
}

Widget _commentTarget(DiffLine line, Widget numbers, VoidCallback? onComment) {
  if (onComment == null) return numbers;
  return Semantics(
    button: true,
    label: 'Comment on line ${lineNumberOf(line)}',
    child: InkWell(
      onTap: onComment,
      child: ExcludeSemantics(child: numbers),
    ),
  );
}

class const SplitLineRow({
  super.key,
  required final DiffLine? left,
  required final DiffLine? right,
  final String language = '',
  final bool wrap = false,
  final bool Function(DiffLine line)? selected,
  final ValueChanged<DiffLine>? onComment,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (left case final hunk? when hunk.kind == .hunk) {
      return Container(
        color: ws.subtle,
        padding: const .only(left: UnifiedLineRow.side),
        alignment: .centerLeft,
        child: _code(context, hunk),
      );
    }
    Widget side(DiffLine? line, {required bool before}) {
      if (line == null) return Expanded(child: ColoredBox(color: ws.subtle));
      final parts = _lineParts(
        context,
        line,
        before ? line.oldNumber : line.newNumber,
      );
      final comment = onComment;
      return Expanded(
        child: Container(
          color: selected?.call(line) == true
              ? ws.accentSubtle
              : parts.background,
          child: Row(
            children: [
              _commentTarget(
                line,
                parts.number,
                comment == null ? null : () => comment(line),
              ),
              parts.sign,
              Expanded(
                child: _code(context, line, language: language, wrap: wrap),
              ),
            ],
          ),
        ),
      );
    }

    final sides = Row(
      crossAxisAlignment: .stretch,
      children: [
        side(left, before: true),
        VerticalDivider(width: 1, color: ws.border),
        side(right, before: false),
      ],
    );
    return wrap ? IntrinsicHeight(child: sides) : sides;
  }
}
