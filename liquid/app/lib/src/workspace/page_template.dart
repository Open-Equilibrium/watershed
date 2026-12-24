import 'package:flutter/widgets.dart';

import '../format.dart' show joinedWithAnd;
import '../rust/api/templates.dart';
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
  final (:value, :note, :shown) = _shownBy(state, table, template);
  return (
    icon: LucideIcons.file,
    label: 'Page template',
    value: value,
    note: note,
    further: shown ? () => _outgrown(state, template!) : null,
    onTap: () => _choose(context, state, table).ignore(),
  );
}

({String value, String? note, bool shown}) _shownBy(
  WorkspaceState state,
  String table,
  String? template,
) {
  if (template == null) return (value: 'None', note: null, shown: false);
  final area = state.areaOfPage(template);
  final page = area == null ? null : state.pages(area).value.byId(template);
  if (page == null) {
    return (
      value: 'Deleted',
      note: 'The Pages of rows that nobody has written on are empty.',
      shown: false,
    );
  }
  final own = state.tables.value.any((known) => known.template == template);
  final String? note;
  if (own) {
    note =
        'Not shown, because it has Tables of its own. Keep one Table and show '
        'it on the template, filtered by “this row”.';
  } else if (area != state.tables.value.byId(table)?.area) {
    note =
        'It lies in ${titled(state.areas.value.byId(area)?.name)}. A Role that '
        'may not read it sees empty Pages.';
  } else {
    note = null;
  }
  return (value: titled(page.title), note: note, shown: !own);
}

Future<String?> _outgrown(WorkspaceState state, String template) async =>
    await state.workspace.templateOutgrown(template: template)
    ? 'It has more than 200 Blocks now. The Pages still show all of them, but '
          'open more slowly.'
    : null;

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
  final choice = await chooseOne<BridgeTemplateEntry>(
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
  await state.templates.showOnRows(table, choice.item?.id);
}

Future<String?> shownOnRows(WorkspaceState state, String template) async {
  final tables = await state.workspace.tablesShowing(template: template);
  if (tables.isEmpty) return null;
  final names = [
    for (final table in tables) titled(state.tables.value.byId(table)?.name),
  ];
  return 'It is the Page template of ${joinedWithAnd(names)}. The Pages of '
      'their rows that nobody has written on become empty.';
}
