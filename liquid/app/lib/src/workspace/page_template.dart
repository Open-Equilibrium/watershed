import 'package:flutter/widgets.dart';

import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chooser.dart';
import 'lookup.dart';
import 'page_icon.dart';
import 'table_view_parts.dart' show MenuSetting;
import 'workspace_state.dart';

MenuSetting pageTemplateSetting(
  BuildContext context,
  WorkspaceState state,
  String table, {
  required String? template,
}) {
  final (:value, :note) = _named(state, table, template);
  return (
    icon: LucideIcons.file,
    label: 'Page template',
    value: value,
    note: note,
    onTap: () => _choose(context, state, table).ignore(),
  );
}

({String value, String? note}) _named(
  WorkspaceState state,
  String table,
  String? template,
) {
  if (template == null) return (value: 'None', note: null);
  final area = state.areaOfPage(template);
  final page = area == null ? null : state.pages(area).value.byId(template);
  if (page == null) return (value: 'Deleted', note: null);
  return (
    value: titled(page.title),
    note: area == state.tables.value.byId(table)?.area
        ? null
        : 'It lies in ${titled(state.areas.value.byId(area)?.name)}. An agent '
              'whose Role may not read it cannot start a Page from it.',
  );
}

Future<void> _choose(
  BuildContext context,
  WorkspaceState state,
  String table,
) async {
  final known = state.tables.value.byId(table);
  final templates = state.templates.usableIn(known?.template);
  final own = [
    for (final template in templates)
      if (template.area != null) template,
  ];
  final choice = await chooseOne<TemplateEntry>(
    context,
    dialogKey: const Key('page template choice'),
    searchKey: const Key('page template search'),
    search: 'Search templates',
    none: 'No templates yet. Save a Page as a template first.',
    heading: 'Yours',
    items: own,
    withNew: true,
    label: (template) => [
      template == null ? 'None' : titled(template.title),
      if (template != null && template.area != known?.area)
        'in ${titled(state.areas.value.byId(template.area)?.name)}',
    ].join(' '),
    icon: (template) => PageIcon(
      template?.icon ?? '',
      fallback: template == null ? LucideIcons.x : LucideIcons.file,
      size: WsMetrics.iconSm,
      color: context.ws.textFaint,
    ),
    rowKey: (template) => Key('page template ${template?.id ?? 'none'}'),
  );
  if (choice == null) return;
  await state.templates.nameFor(table, choice.item?.id);
}
