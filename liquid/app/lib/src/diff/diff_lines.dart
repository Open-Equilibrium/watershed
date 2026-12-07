import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../highlight.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_model.dart';
import 'review_comments.dart';

({Color? background, Widget number, Widget sign}) _lineParts(
  BuildContext context,
  DiffLine line,
  int? value,
) {
  final ws = context.ws;
  final (background, gutter, sign) = switch (line.kind) {
    DiffKind.added => (ws.diffAdd, ws.diffAddStrong, '+'),
    DiffKind.removed => (ws.diffDel, ws.diffDelStrong, '−'),
    DiffKind.hunk => (ws.subtle, ws.subtle, ''),
    DiffKind.context => (null, null, ''),
  };
  return (
    background: background,
    number: Container(
      width: 44,
      color: gutter,
      padding: const EdgeInsets.only(right: WsMetrics.space4),
      alignment: Alignment.centerRight,
      child: Text(
        value?.toString() ?? '',
        style: TextStyle(
          color: ws.textMuted,
          fontSize: WsMetrics.fsSmall,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    ),
    sign: SizedBox(
      width: 20,
      child: Text(
        sign,
        textAlign: TextAlign.center,
        style: TextStyle(
          color: line.kind == DiffKind.added ? ws.success : ws.danger,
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
  if (line.kind == DiffKind.hunk) {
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
    maxLines: wrap ? null : 1,
    overflow: TextOverflow.clip,
    softWrap: wrap,
  );
}

class UnifiedLineRow extends StatelessWidget {
  const UnifiedLineRow({
    super.key,
    required this.line,
    this.language = '',
    this.wrap = false,
    this.selected = false,
    this.onComment,
  });

  static const height = 22.0;

  static double heightIn(TextScaler scaler) => math.max(
    height,
    scaler.scale(WsMetrics.fsMono) * WsMetrics.lhMono / WsMetrics.fsMono,
  );

  static const gutter = 44.0 + 44.0 + 20.0;

  static const side = 44.0 + 20.0;

  final DiffLine line;
  final String language;
  final bool wrap;

  /// Within a comment's selected lines.
  final bool selected;

  /// Starts a comment on this line when its number is pressed; null where none can start.
  final VoidCallback? onComment;

  @override
  Widget build(BuildContext context) {
    final old = _lineParts(context, line, line.oldNumber);
    final now = _lineParts(context, line, line.newNumber);
    final numbers = Row(children: [old.number, now.number]);
    return Container(
      color: selected ? context.ws.accentSubtle : old.background,
      child: Row(
        children: [
          _commentTarget(line, numbers, onComment),
          old.sign,
          Expanded(
            child: _code(context, line, language: language, wrap: wrap),
          ),
        ],
      ),
    );
  }
}

/// A line's number as a comment's start when [onComment] is set: pressing it starts one there.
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

class SplitLineRow extends StatelessWidget {
  const SplitLineRow({
    super.key,
    required this.row,
    this.language = '',
    this.wrap = false,
    this.selected,
    this.onComment,
  });

  final SplitRow row;
  final String language;
  final bool wrap;

  /// Whether a side's line is within a comment's selected lines.
  final bool Function(DiffLine line)? selected;

  /// Starts a comment on a side's line when its number is pressed; null where none can start.
  final ValueChanged<DiffLine>? onComment;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (row.hunk case final hunk?) {
      return Container(
        color: ws.subtle,
        padding: const EdgeInsets.only(left: UnifiedLineRow.side),
        alignment: Alignment.centerLeft,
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
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        side(row.left, before: true),
        VerticalDivider(width: 1, color: ws.border),
        side(row.right, before: false),
      ],
    );
    // A wrapped line has no fixed height, so the sides take the taller of the two.
    return wrap ? IntrinsicHeight(child: sides) : sides;
  }
}
