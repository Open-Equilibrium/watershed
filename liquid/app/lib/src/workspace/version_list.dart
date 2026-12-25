import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef VersionEntry = ({String time, String who, Color color, String note});

class const VersionList({
  super.key,
  required final String title,
  required final int length,
  required final VersionEntry Function(int index) entry,
  required final int? chosen,
  required final ValueChanged<int> onChoose,
  final VoidCallback? onMore,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListView.builder(
      padding: const .all(WsMetrics.space3),
      itemCount: 1 + length + (onMore == null ? 0 : 1),
      itemBuilder: (context, index) {
        if (index == 0) {
          return Padding(
            padding: const .fromLTRB(
              WsMetrics.space2,
              0,
              WsMetrics.space2,
              WsMetrics.space2,
            ),
            child: Text(title, style: smallStyle(ws.textFaint)),
          );
        }
        if (index > length) {
          onMore!();
          return const SizedBox.shrink();
        }
        final (:time, :who, :color, :note) = entry(index - 1);
        return InkWell(
          borderRadius: .circular(WsMetrics.radius),
          onTap: () => onChoose(index - 1),
          child: Container(
            padding: const .symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space2,
            ),
            decoration: roundedBox(chosen == index - 1 ? ws.selected : null),
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Text(time),
                AddressedText(
                  who,
                  style: smallStyle(color, WsMetrics.fwSemibold),
                ),
                if (note.isNotEmpty)
                  Text(note, style: smallStyle(ws.textMuted)),
              ],
            ),
          ),
        );
      },
    );
  }
}
