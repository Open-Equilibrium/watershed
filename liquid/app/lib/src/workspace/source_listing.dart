import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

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
    Widget row(List<Widget> cells, {VoidCallback? onTap, Key? key}) => InkWell(
      key: key,
      onTap: onTap,
      child: Container(
        height: WsMetrics.rowTable,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: ruledBox(ws),
        child: Row(children: cells),
      ),
    );
    return Container(
      key: const Key('source listing'),
      clipBehavior: .antiAlias,
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          row([
            Expanded(child: Text('Name', style: faint)),
            SizedBox(width: 110, child: Text('Kind', style: faint)),
            SizedBox(
              width: 90,
              child: Text('Size', style: faint, textAlign: .right),
            ),
            const SizedBox(width: WsMetrics.space4),
            SizedBox(width: 80, child: Text('Modified', style: faint)),
          ]),
          Expanded(
            child: entries.isEmpty
                ? Padding(
                    padding: const .all(WsMetrics.space4),
                    child: Text('This folder is empty.', style: faint),
                  )
                : ListView.builder(
                    itemCount: entries.length,
                    itemBuilder: (context, at) {
                      final entry = entries[at];
                      return row(
                        key: ValueKey('source entry ${entry.name}'),
                        onTap: () => onOpen(
                          inside.isEmpty ? entry.name : '$inside/${entry.name}',
                        ),
                        [
                          Icon(
                            sourceIcon(entry.name, folder: entry.folder),
                            size: 14,
                            color: ws.textFaint,
                          ),
                          const SizedBox(width: WsMetrics.space2),
                          Expanded(
                            child: Text(
                              entry.name,
                              maxLines: 1,
                              overflow: .ellipsis,
                            ),
                          ),
                          SizedBox(
                            width: 110,
                            child: Text(
                              entry.folder ? 'Folder' : kindOf(entry.name),
                            ),
                          ),
                          SizedBox(
                            width: 90,
                            child: Text(
                              entry.folder ? '—' : fileSize(entry.size.toInt()),
                              textAlign: .right,
                            ),
                          ),
                          const SizedBox(width: WsMetrics.space4),
                          SizedBox(
                            width: 80,
                            child: Text(
                              entry.modified == null
                                  ? ''
                                  : day.format(
                                      .fromMillisecondsSinceEpoch(
                                        entry.modified!.toInt(),
                                      ),
                                    ),
                            ),
                          ),
                        ],
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
