import 'package:flutter/material.dart';

import '../highlight.dart';
import '../rust/api/diff_lines.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_lines.dart';
import 'diff_model.dart';

class const FileComparison({
  super.key,
  required final String name,
  required final String before,
  required final String after,
  required final String left,
  required final String right,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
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
