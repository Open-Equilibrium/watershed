import 'package:flutter/material.dart';

import '../diff/diff_model.dart';
import '../diff/whitespace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

List<String> _lines(String text) {
  final lines = text.split('\n');
  if (lines.length > 1 && lines.last.isEmpty) lines.removeLast();
  return text.isEmpty ? const [] : lines;
}

List<DiffLine> compactDiff(String ours, String theirs) {
  final all = matchedLines(
    [for (final line in _lines(ours)) DiffLine(.removed, line)],
    [for (final line in _lines(theirs)) DiffLine(.added, line)],
  );
  bool changed(int index) =>
      index >= 0 && index < all.length && all[index].kind != .context;
  final shown = <DiffLine>[];
  var gap = false;
  for (final (index, line) in all.indexed) {
    if (changed(index) || changed(index - 1) || changed(index + 1)) {
      if (gap && shown.isNotEmpty) {
        shown.add(const DiffLine(.hunk, '⋯'));
      }
      gap = false;
      shown.add(line);
    } else {
      gap = true;
    }
  }
  return shown;
}

class const CompactDiff({
  super.key,
  required final String name,
  required final List<DiffLine> lines,
  required final String host,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final legend = TextStyle(
      color: ws.textMuted,
      fontSize: WsMetrics.fsSmall,
      height: 1.5,
    );
    return Semantics(
      container: true,
      label: 'Differences, Workspace then $host',
      child: Container(
        margin: const .only(top: WsMetrics.space2),
        clipBehavior: .antiAlias,
        decoration: BoxDecoration(
          color: ws.recess,
          borderRadius: .circular(WsMetrics.radius),
          border: .all(color: ws.border),
        ),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Container(
              padding: const .symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              decoration: BoxDecoration(
                border: Border(bottom: BorderSide(color: ws.border)),
              ),
              child: Row(
                spacing: WsMetrics.space4,
                children: [
                  Text(name, style: legend.copyWith(color: ws.text)),
                  Text('− Workspace', style: legend),
                  Text('+ $host', style: legend),
                ],
              ),
            ),
            for (final line in lines) _line(context, line),
          ],
        ),
      ),
    );
  }

  Widget _line(BuildContext context, DiffLine line) {
    final ws = context.ws;
    final (sign, fill) = switch (line.kind) {
      .removed => ('−', ws.diffDel),
      .added => ('+', ws.diffAdd),
      _ => (' ', null),
    };
    final style = monoStyle(context).copyWith(fontSize: WsMetrics.fsSmall);
    return Container(
      color: fill,
      padding: const .symmetric(horizontal: WsMetrics.space3),
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: line.kind == .hunk ? '' : '$sign ',
              style: TextStyle(
                fontWeight: fill == null ? null : .w700,
                color: fill == null ? ws.textMuted : ws.text,
              ),
            ),
            TextSpan(
              text: line.text,
              style: line.kind == .hunk ? TextStyle(color: ws.textMuted) : null,
            ),
          ],
        ),
        style: style,
        softWrap: false,
        overflow: .fade,
      ),
    );
  }
}
