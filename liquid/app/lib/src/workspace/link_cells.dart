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

class LinkChips extends StatelessWidget {
  const LinkChips({super.key, required this.links, this.onOpen});

  final List<BridgeLinkedRow> links;
  final ValueChanged<String>? onOpen;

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
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.subtle),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (link.page) ...[
                    const RowPageMark(size: 12),
                    const SizedBox(width: WsMetrics.space1),
                  ],
                  Flexible(
                    child: Text(
                      link.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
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

class LinkPicker extends StatelessWidget {
  const LinkPicker({
    super.key,
    required this.heading,
    required this.choices,
    required this.chosen,
    required this.onChoose,
    this.onChangeTable,
  });

  final String heading;
  final List<LinkChoice> choices;
  final Set<String> chosen;
  final ValueChanged<String> onChoose;
  final VoidCallback? onChangeTable;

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
