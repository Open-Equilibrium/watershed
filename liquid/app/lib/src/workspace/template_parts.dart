import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/templates.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';

String _missing(MissingPart missing) => switch (missing) {
  .agent => 'an agent',
  .project => 'a project',
  .access => 'an access',
  .trigger => 'a trigger',
  .message => 'a message',
  .task => 'a task',
  .change => 'a change',
  .condition => 'a condition value',
};

String missingText(Iterable<MissingPart> missing) =>
    joinedWithAnd([for (final part in missing) _missing(part)]);

String _tables(List<BridgePreviewTable> tables) => [
  '${[for (final (index, table) in tables.indexed) '${titled(table.name)} with ${index == 0 ? plural(table.fields, 'field') : table.fields}'].join(', ')}.',
  for (final table in tables)
    if (table.links.isNotEmpty)
      '${titled(table.name)} link to ${joinedWithAnd([...table.links.map(titled)])}.',
].join(' ');

String _automations(List<String> automations) =>
    '${automations.map(titled).join(', ')}. '
    'Only you can switch ${automations.length == 1 ? 'it' : 'them'} on.';

class const TemplateParts(final BridgeTemplatePreview preview, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeTemplatePreview(
      :pages,
      :tables,
      :apps,
      :shared,
      :templates,
      :automations,
    ) = preview;
    final rows = <(IconData, String, String)>[
      if (pages.isNotEmpty)
        (
          LucideIcons.fileText,
          '${plural(pages.length, 'Page')} inside',
          pages.map(titled).join(', '),
        ),
      if (tables.isNotEmpty)
        (LucideIcons.table, plural(tables.length, 'Table'), _tables(tables)),
      if (apps.isNotEmpty)
        (
          LucideIcons.appWindow,
          plural(apps.length, 'App'),
          apps.map(titled).join(', '),
        ),
      if (shared.isNotEmpty)
        (
          LucideIcons.link,
          'Shared',
          '${shared.map(titled).join(', ')}. Nothing of '
              '${shared.length == 1 ? 'it' : 'them'} is copied.',
        ),
      if (templates.isNotEmpty)
        (
          LucideIcons.filePlus,
          plural(templates.length, 'template'),
          '${templates.map(titled).join(', ')}, for the Pages its '
              'Automations make.',
        ),
      if (automations.isNotEmpty)
        (
          LucideIcons.zap,
          '${plural(automations.length, 'Automation')}, off',
          _automations(automations),
        ),
    ];
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        for (final (icon, name, text) in rows)
          Row(
            crossAxisAlignment: .start,
            spacing: WsMetrics.space3,
            children: [
              Padding(
                padding: const .only(top: 2),
                child: Icon(icon, size: WsMetrics.iconMd, color: ws.textFaint),
              ),
              Expanded(
                child: Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: '$name  ',
                        style: uiStyle(ws.text, WsMetrics.fwMedium),
                      ),
                      TextSpan(text: text, style: uiStyle(ws.textMuted)),
                    ],
                  ),
                ),
              ),
            ],
          ),
      ],
    );
  }
}
