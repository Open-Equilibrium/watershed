import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/templates.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'table_tabs.dart';

String _missing(BridgeMissing missing) => switch (missing) {
  .agent => 'an agent',
  .project => 'a project',
  .access => 'an access',
};

String missingText(Iterable<BridgeMissing> missing) =>
    joinedWithAnd([for (final part in missing) _missing(part)]);

String _tables(List<BridgePreviewTable> tables) => [
  '${[for (final (index, table) in tables.indexed) '${titled(table.name)} with ${index == 0 ? plural(table.fields, 'field') : table.fields}'].join(', ')}.',
  for (final table in tables)
    if (table.links.isNotEmpty)
      '${titled(table.name)} link to ${joinedWithAnd([...table.links.map(titled)])}.',
].join(' ');

String _view(BridgePreviewView view) => switch (view) {
  BridgePreviewView(layout: null, name: '', :final by?) => 'Chart by $by',
  BridgePreviewView(layout: null, name: '') => 'Chart',
  BridgePreviewView(layout: null, :final name) => name,
  BridgePreviewView(:final layout?, :final name, :final by) =>
    '${name.isEmpty ? layoutName(layout) : name}${by == null ? '' : ' by $by'}',
};

String _automations(
  List<BridgePreviewAutomation> automations, {
  required bool proposed,
}) {
  final names = '${automations.map((known) => titled(known.name)).join(', ')}.';
  if (proposed) {
    return '$names Only you can switch ${automations.length == 1 ? 'it' : 'them'} on.';
  }
  final needs = [
    for (final known in automations)
      if (known.missing.isNotEmpty)
        automations.length == 1
            ? 'Needs ${missingText(known.missing)}'
            : '“${titled(known.name)}” needs ${missingText(known.missing)}',
  ];
  return needs.isEmpty
      ? names
      : '$names ${needs.join(', ')} before you can switch it on.';
}

class const TemplateParts(
  final BridgeTemplatePreview preview, {
  super.key,
  final bool proposed = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeTemplatePreview(
      :pages,
      :tables,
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
      if (shared.isNotEmpty)
        (
          LucideIcons.link,
          'The same ${shared.length == 1 ? 'Table' : 'Tables'}',
          '${shared.map(titled).join(', ')}. Nothing of '
              '${shared.length == 1 ? 'it' : 'them'} is copied.',
        ),
      if (!proposed && preview.views.isNotEmpty)
        (
          LucideIcons.kanban,
          plural(preview.views.length, 'View'),
          preview.views.map(_view).join(', '),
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
          _automations(automations, proposed: proposed),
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

class const TemplateBoard(final List<BridgePreviewColumn> columns, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ExcludeSemantics(
      child: SizedBox(
        height: 138,
        child: ListView.separated(
          scrollDirection: .horizontal,
          itemCount: columns.length,
          separatorBuilder: (_, _) => const SizedBox(width: WsMetrics.space3),
          itemBuilder: (context, index) => Container(
            width: 134,
            padding: const .all(WsMetrics.space2),
            decoration: roundedBox(ws.subtle),
            clipBehavior: .antiAlias,
            child: OverflowBox(
              alignment: .topCenter,
              maxHeight: .infinity,
              child: Column(
                crossAxisAlignment: .stretch,
                spacing: WsMetrics.space2,
                children: [
                  Align(
                    alignment: .centerStart,
                    child: OptionTag(columns[index].option),
                  ),
                  for (final card in columns[index].cards)
                    Container(
                      padding: const .symmetric(
                        horizontal: WsMetrics.space3,
                        vertical: WsMetrics.space2,
                      ),
                      decoration: roundedBox(ws.surface, border: ws.border),
                      child: Text(
                        titled(card),
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: compactStyle(ws.text),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
