import 'package:flutter/material.dart';

import '../rust/api/events.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_model.dart';

Widget diffWithTree({
  required Widget stack,
  required bool showTree,
  required List<BridgeFileChange> Function() files,
  Iterable<String> unchanged = const [],
  List<Widget> above = const [],
  required Set<String> folded,
  required String? selected,
  required ValueChanged<String> onTap,
  required ValueChanged<String> onFold,
}) => LayoutBuilder(
  builder: (context, box) {
    if (!showTree) return stack;
    bool hidden(FileRow row) => folded.any(
      (folder) =>
          row.folder.startsWith('$folder/') ||
          (row.path != null && row.folder == folder),
    );
    return Row(
      children: [
        Expanded(child: stack),
        SizedBox(
          width: box.maxWidth * 0.4,
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border(left: BorderSide(color: context.ws.border)),
            ),
            child: ListView(
              padding: const .all(WsMetrics.space3),
              children: [
                ...above,
                for (final row in fileTree(files(), unchanged: unchanged))
                  if (!hidden(row))
                    FileTile(
                      row: row,
                      selected: row.path != null && row.path == selected,
                      folded: folded.contains(row.folder),
                      onTap: onTap,
                      onFold: onFold,
                    ),
              ],
            ),
          ),
        ),
      ],
    );
  },
);

class const FileTile({
  super.key,
  required final FileRow row,
  required final bool selected,
  required final bool folded,
  required final ValueChanged<String> onTap,
  required final ValueChanged<String> onFold,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final FileRow(:path, :change) = row;
    Widget letter(String mark, Color color) =>
        Text(mark, style: smallStyle(color, WsMetrics.fwSemibold));
    final lead = switch (change?.status) {
      .added => letter('A', ws.success),
      .deleted => letter('D', ws.danger),
      .modified => letter('M', ws.warning),
      .renamed => letter('R', ws.accent),
      null when path != null => null,
      null => Icon(
        folded ? LucideIcons.chevronRight : LucideIcons.chevronDown,
        size: 14,
        color: ws.textFaint,
      ),
    };
    return InkWell(
      canRequestFocus: false,
      onTap: path == null ? () => onFold(row.folder) : () => onTap(path),
      borderRadius: .circular(WsMetrics.radius),
      child: Container(
        height: WsMetrics.rowNav,
        padding: .only(
          left: WsMetrics.space3 + row.depth * WsMetrics.space5,
          right: WsMetrics.space3,
        ),
        decoration: roundedBox(selected ? ws.selected : null),
        child: Row(
          children: [
            SizedBox(width: 16, child: lead),
            if (path == null) ...[
              const SizedBox(width: WsMetrics.space1),
              Icon(LucideIcons.folder, size: 14, color: ws.textFaint),
            ],
            const SizedBox(width: WsMetrics.space2),
            Expanded(
              child: Text(
                row.name,
                overflow: .ellipsis,
                style: compactStyle(selected ? ws.text : ws.textMuted),
              ),
            ),
            if (change != null)
              Text.rich(
                TextSpan(
                  children: [
                    if (change.added > 0)
                      TextSpan(
                        text: '+${change.added} ',
                        style: TextStyle(color: ws.success),
                      ),
                    if (change.removed > 0)
                      TextSpan(
                        text: '−${change.removed}',
                        style: TextStyle(color: ws.danger),
                      ),
                  ],
                ),
                style: const TextStyle(fontSize: WsMetrics.fsSmall),
              ),
          ],
        ),
      ),
    );
  }
}
