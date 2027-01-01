import 'package:flutter/material.dart';

import '../controls.dart';
import '../highlight.dart';
import '../rust/api/diff_lines.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'change_look.dart';
import 'diff_lines.dart';
import 'diff_model.dart';

class const FileComparison({
  super.key,
  required final String name,
  required final String before,
  required final String after,
  required final String left,
  required final String right,
  final bool? fullText,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (fullText case final full?) {
      if (!full &&
          before != after &&
          before.length + after.length > 128 * 1024) {
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            const Text('Large change · Showing both files in full'),
            for (final (label, text) in [(left, before), (right, after)]) ...[
              Text(label, style: compactStyle(context.ws.textMuted)),
              _Literal('', text, true, key: ValueKey((label, text))),
            ],
          ],
        );
      }
      return _Literal(
        before,
        after,
        full,
        key: ValueKey((before, after, full)),
      );
    }
    final ws = context.ws;
    final legend = smallStyle(ws.textMuted);
    final lines = DiffLines(differingLines(before: before, after: after));
    return Semantics(
      container: true,
      label: 'Differences, $left then $right',
      child: Container(
        margin: const .only(top: WsMetrics.space2),
        clipBehavior: .antiAlias,
        decoration: roundedBox(ws.recess, border: ws.border),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Padding(
              padding: const .symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              child: Wrap(
                spacing: WsMetrics.space4,
                children: [
                  Text(name, style: legend.copyWith(color: ws.text)),
                  Text('− $left', style: legend),
                  Text('+ $right', style: legend),
                ],
              ),
            ),
            for (final (index, line) in lines.indexed)
              if (index > 0 || line.kind != .hunk)
                UnifiedLineRow(
                  line: line.kind == .hunk ? const DiffLine(.hunk, '⋯') : line,
                  language: languageOf(name),
                  wrap: true,
                ),
          ],
        ),
      ),
    );
  }
}

final invisibleMarker = RegExp(r'<U\+[0-9A-F]{4,6}>');

class const _Literal(
  final String before,
  final String after,
  final bool full, {
  super.key,
}) extends StatefulWidget {
  @override
  State<_Literal> createState() => _LiteralState();
}

class _LiteralState() extends State<_Literal> {
  static const _page = 100;
  int start = 0;
  late final text = widget.after;
  late final rows = text.split('\n');
  late final lines = widget.full || widget.before == text
      ? null
      : DiffLines(completeDiff(before: widget.before, after: text));
  late final count = lines == null
      ? rows.length - (rows.last.isEmpty ? 1 : 0)
      : lines!.length - 1;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (count > _page)
          Wrap(
            alignment: .spaceBetween,
            children: [
              if (start > 0)
                GhostButton(
                  label: 'Previous',
                  onPressed: () => setState(() => start -= _page),
                ),
              Text('${start + 1}–${(start + _page).clamp(0, count)} of $count'),
              if (start + _page < count)
                GhostButton(
                  label: 'Next',
                  onPressed: () => setState(() => start += _page),
                ),
            ],
          ),
        if (count <= 0) Text('Empty file', style: smallStyle(ws.textMuted)),
        for (var i = start; i < start + _page && i < count; i++)
          _row(
            context,
            lines?[i + 1] ?? DiffLine(.context, rows[i], newNumber: i + 1),
          ),
        if (text.isNotEmpty && !text.endsWith('\n'))
          Text('No final newline', style: smallStyle(ws.textMuted)),
        if (!widget.full &&
            widget.before.isNotEmpty &&
            !widget.before.endsWith('\n'))
          Text(
            'No final newline in previous file',
            style: smallStyle(ws.textMuted),
          ),
      ],
    );
  }

  Widget _row(BuildContext context, DiffLine line) {
    if (line.text.length > 8192) {
      final chunks = RegExp(
        r'(?:<U\+[0-9A-F]{4,6}>|.){1,512}',
        unicode: true,
        dotAll: true,
      );
      return Column(
        children: [
          for (final part in chunks.allMatches(line.text))
            _row(
              context,
              DiffLine(
                line.kind,
                part[0]!,
                oldNumber: line.oldNumber,
                newNumber: line.newNumber,
              ),
            ),
        ],
      );
    }
    final ws = context.ws;
    final look = changeLook(ws, line.kind);
    final children = <TextSpan>[];
    line.text.splitMapJoin(
      invisibleMarker,
      onMatch: (m) {
        children.add(
          TextSpan(
            text: m[0],
            style: TextStyle(
              color: ws.warning,
              backgroundColor: ws.warningSubtle,
            ),
          ),
        );
        return '';
      },
      onNonMatch: (s) {
        children.add(TextSpan(text: s));
        return '';
      },
    );
    return ColoredBox(
      color: look.fill ?? ws.recess,
      child: Row(
        crossAxisAlignment: .start,
        children: [
          SizedBox(
            width: 32,
            child: Text(
              '${line.newNumber ?? line.oldNumber}',
              textAlign: .center,
              style: smallStyle(ws.textMuted),
            ),
          ),
          SizedBox(
            width: 18,
            child: Text(
              look.sign,
              semanticsLabel: look.name,
              style: codeStyle(context),
            ),
          ),
          Expanded(
            child: Text.rich(
              TextSpan(children: children),
              style: codeStyle(context),
              textDirection: .ltr,
            ),
          ),
        ],
      ),
    );
  }
}
