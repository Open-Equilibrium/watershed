import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'formula_text.dart';
import 'moved_rows.dart' show MovedLinks;
import 'row_page_mark.dart';

List<Suggestion> linkedSuggestions(BridgeDatabase database) => [
  for (final field in database.fields)
    suggestReference(
      '${database.name}.${field.name}',
      'Field',
      '{${field.id}}',
    ),
];

class const LinkChips({
  super.key,
  required final List<BridgeLinkedRow> links,
  final ValueChanged<String>? onOpen,
  final MovedLinks? moved,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space1,
      runSpacing: WsMetrics.space1,
      children: [
        for (final link in links) ...[
          _opened(
            link,
            Container(
              padding: const .symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.subtle),
              child: Row(
                mainAxisSize: .min,
                children: [
                  if (link.page) ...[
                    const RowPageMark(size: 12),
                    const SizedBox(width: WsMetrics.space1),
                  ],
                  Flexible(
                    child: Text.rich(
                      TextSpan(
                        children: [
                          if (link.shownId case final id?)
                            TextSpan(
                              text: '$id  ',
                              style: TextStyle(color: ws.textMuted),
                            ),
                          TextSpan(text: link.name),
                        ],
                      ),
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if ((link.moved, moved) case (final table?, final moved?))
            Tooltip(
              message:
                  'New links are picked from ${moved.from} only. Sums over '
                  'this field count ${moved.from} rows.',
              child: Text(
                'now in ${moved.named(table)}',
                style: smallStyle(ws.textMuted),
              ),
            ),
        ],
      ],
    );
  }

  Widget _opened(BridgeLinkedRow link, Widget chip) => switch (onOpen) {
    final open? => Semantics(
      link: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: ValueKey('linked ${link.id}'),
          onTap: () => open(link.id),
          child: chip,
        ),
      ),
    ),
    null => chip,
  };
}
