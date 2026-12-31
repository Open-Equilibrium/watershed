import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'source_kind.dart';

class const SourceListing({
  super.key,
  required final List<BridgeFileEntry> entries,
  required final int ignored,
  required final VoidCallback onIgnored,
  required final String inside,
  required final ValueChanged<String> onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = compactStyle(ws.textFaint);
    final day = DateFormat.MMMd('en_US');
    Widget row(
      List<Widget> name, {
      (String, String, String)? details,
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
            if (details case (final kind, final size, final modified)) ...[
              SizedBox(width: 110, child: Text(kind, style: style)),
              SizedBox(
                width: 90,
                child: Text(size, style: style, textAlign: .right),
              ),
              const SizedBox(width: WsMetrics.space4),
              SizedBox(width: 80, child: Text(modified, style: style)),
            ],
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
            details: ('Kind', 'Size', 'Modified'),
            style: faint,
          ),
          Expanded(
            child: entries.isEmpty && ignored == 0
                ? Padding(
                    padding: const .all(WsMetrics.space4),
                    child: Text('This folder is empty.', style: faint),
                  )
                : ListView.builder(
                    itemCount: entries.length + (ignored == 0 ? 0 : 1),
                    itemBuilder: (context, at) {
                      if (at == entries.length) {
                        return row([
                          Icon(
                            LucideIcons.eyeOff,
                            size: 14,
                            color: ws.textFaint,
                          ),
                          const SizedBox(width: WsMetrics.space2),
                          Expanded(child: OneLine('$ignored ignored', faint)),
                        ], onTap: onIgnored);
                      }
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
                        details: (
                          folder ? 'Folder' : kindOf(name),
                          folder ? '—' : fileSize(size.toInt()),
                          modified == null
                              ? ''
                              : day.format(
                                  .fromMillisecondsSinceEpoch(modified.toInt()),
                                ),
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
