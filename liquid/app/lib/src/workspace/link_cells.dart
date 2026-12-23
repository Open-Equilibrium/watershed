import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'formula_text.dart';
import 'row_page_mark.dart';

List<Suggestion> linkedSuggestions(BridgeDatabase database) => [
  for (final field in database.fields)
    Suggestion(
      '${database.name}.${field.name}',
      'Field',
      reference: Reference('{${field.id}}', '${database.name}.${field.name}'),
    ),
];

class const LinkChips({
  super.key,
  required final List<BridgeLinkedRow> links,
  final ValueChanged<String>? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space1,
      runSpacing: WsMetrics.space1,
      children: [
        for (final link in links)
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
                    child: Text(
                      link.name,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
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

typedef LinkChoice = ({String id, String name});

class const LinkPicker({
  super.key,
  required final String heading,
  required final List<LinkChoice> choices,
  required final Set<String> chosen,
  required final ValueChanged<String> onChoose,
  final VoidCallback? onChangeTable,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Menu(
    width: 280,
    entries: [
      MenuHeading(heading),
      for (final choice in choices)
        MenuRow(
          key: ValueKey('link choice ${choice.id}'),
          label: choice.name,
          checked: chosen.contains(choice.id),
          onTap: () => onChoose(choice.id),
        ),
      if (choices.isEmpty) const MenuHeading('No rows yet'),
      if (onChangeTable case final change?) ...[
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.arrowLeftRight,
          label: 'Change table…',
          onTap: change,
        ),
      ],
    ],
  );
}
