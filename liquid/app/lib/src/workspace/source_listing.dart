import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../rust/api/source.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'source_kind.dart';

class const SourceListing({
  super.key,
  required final List<BridgeFileEntry> entries,
  required final String inside,
  required final ValueChanged<String> onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = compactStyle(ws.textFaint);
    final day = DateFormat.MMMd('en_US');
    Widget row(
      List<Widget> name,
      String kind,
      String size,
      String modified, {
      TextStyle? style,
      VoidCallback? onTap,
      Key? key,
    }) => InkButton(
      key: key,
      onTap: onTap,
      child: Container(
        height: WsMetrics.rowTable,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: ruledBox(ws),
        child: Row(
          children: [
            ...name,
            SizedBox(width: 110, child: Text(kind, style: style)),
            SizedBox(
              width: 90,
              child: Text(size, style: style, textAlign: .right),
            ),
            const SizedBox(width: WsMetrics.space4),
            SizedBox(width: 80, child: Text(modified, style: style)),
          ],
        ),
      ),
    );
    return Container(
      key: const Key('source listing'),
      clipBehavior: .antiAlias,
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          row(
            [Expanded(child: Text('Name', style: faint))],
            'Kind',
            'Size',
            'Modified',
            style: faint,
          ),
          Expanded(
            child: entries.isEmpty
                ? Padding(
                    padding: const .all(WsMetrics.space4),
                    child: Text('This folder is empty.', style: faint),
                  )
                : ListView.builder(
                    itemCount: entries.length,
                    itemBuilder: (context, at) {
                      final BridgeFileEntry(:name, :folder, :size, :modified) =
                          entries[at];
                      return row(
                        [
                          Icon(
                            sourceIcon(name, folder: folder),
                            size: 14,
                            color: ws.textFaint,
                          ),
                          const SizedBox(width: WsMetrics.space2),
                          Expanded(child: OneLine(name, null)),
                        ],
                        folder ? 'Folder' : kindOf(name),
                        folder ? '—' : fileSize(size.toInt()),
                        modified == null
                            ? ''
                            : day.format(
                                .fromMillisecondsSinceEpoch(modified.toInt()),
                              ),
                        key: ValueKey('source entry $name'),
                        onTap: () =>
                            onOpen(inside.isEmpty ? name : '$inside/$name'),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
