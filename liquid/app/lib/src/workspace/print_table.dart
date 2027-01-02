import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'calendar_layout.dart';
import 'cell_values.dart';
import 'joined_data.dart';
import 'lookup.dart';
import 'moved_cell.dart';
import 'page_views.dart';
import 'print_html.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'table_rows.dart';
import 'table_tabs.dart';
import 'total_menu.dart';
import 'workspace_state.dart';

class PrintTable(
  final PrintHtml html,
  final NumberFormat numbers,
  final String locale,
  final void Function(String)? progress,
) {
  late final days = shownDays(locale);
  StringBuffer get out => html.body;

  String _cell(BridgeField field, BridgeRow row) {
    final value = cellOf(row, field.id);
    if (value == null) return '';
    return escaped(switch (value.kind) {
      .links => value.links.map(linkedTitle).join(', '),
      .files => value.files.map((file) => file.name).join(', '),
      .agent => value.worker?.agent?.name ?? 'Thread',
      _ => cellPlainText(field, value, numbers, days),
    });
  }

  Future<void> fields(WorkspaceState state, BridgeRowPage place) async {
    final database = (await state.read(query(.database, block: place.table)))
        .database;
    final row = (await state.read(
      query(.rows, block: place.table, row: place.row),
    )).rows.single;
    for (final field in database!.fields.besideTitle) {
      out.write('<p><b>${escaped(field.name)}</b>  ${_cell(field, row)}</p>');
    }
  }

  Future<void> write(
    PageViews page,
    BridgeView view,
    void Function(String, String)? include,
  ) => retryTableRead(() async {
    final part = PrintHtml();
    final pages = <(String, String)>{};
    await PrintTable(part, numbers, locale, progress)._read(
      page,
      view,
      include == null ? null : (table, row) => pages.add((table, row)),
    );
    out.write(part.body);
    for (final (table, row) in pages) {
      include!(table, row);
    }
  });

  Future<void> _read(
    PageViews page,
    BridgeView view,
    void Function(String, String)? include,
  ) async {
    final state = page.state;
    final live = page.tableQueries[view.id]?.call();
    final block = view.block;
    final answer = await state.read(
      view.tables.isEmpty
          ? query(.database, block: block)
          : query(.joinedTables, page: page.page, view: view.id),
    );
    final joined = answer.joined;
    final fields = joined?.shownFields ?? answer.database?.fields;
    if (fields == null || fields.isEmpty) {
      html.box('Table unavailable');
      return;
    }
    final id =
        live?.tab.id ?? await state.workspace.remembered(key: 'tab/${view.id}');
    final tab =
        live?.tab ??
        view.tabs.byId(id) ??
        view.tabs.firstOrNull ??
        tabOfLayout(.table);
    final calendar = tab.layout == .calendar;
    final date = calendar
        ? fields.byId(tab.date) ??
              fields.where((field) => field.kind == .date).firstOrNull
        : null;
    final filters = [...tab.filters];
    if (calendar) {
      if (date == null) {
        html.box('Calendar without a date field');
        return;
      }
      final now = DateTime.now();
      final (first, weeks) = calendarSpan(
        live?.month ?? DateTime(now.year, now.month),
        tab.week,
        state.weekBegins,
      );
      filters.add(
        BridgeFilter(
          field: date.id,
          matches: .between,
          value: textValue(.date, isoDay(first)),
          until: isoDay(
            DateTime(first.year, first.month, first.day + 7 * weeks - 1),
          ),
        ),
      );
    }
    final grouped = calendar
        ? null
        : fields.byId(tab.group) ??
              (tab.layout == .board
                  ? fields
                        .where(
                          (field) =>
                              field.kind == .select && field.id != tableColumn,
                        )
                        .firstOrNull
                  : null);
    if (tab.layout == .board && grouped == null) {
      html.box('Board without a grouping field');
      return;
    }
    final split = grouped == null ? null : fields.byId(tab.subGroup);
    final columns = tab.layout == .table
        ? fields
        : <BridgeField>{
            ?fields.title,
            ?grouped,
            ?split,
            ?date,
            if (!calendar || tab.cards != null)
              ...cardFieldsOf(tab, fields, {}),
          }.toList();
    final data = joined == null
        ? null
        : JoinedData(
            page,
            block,
            view: view.id,
            joined: joined,
            numbers: numbers,
            days: locale,
          );
    final setup = (
      tab: tab.layout == .table || tab.layout == .list
          ? copiedTab(tab, folded: const [], subFolded: const [])
          : tab,
      sorts: tab.sorts,
      filters: filters,
      search: calendar ? null : live?.search,
      grouped: grouped,
      split: split,
    );
    final rows = TableRows(
      state: state,
      block: block,
      page: page.page,
      view: joined == null ? null : view.id,
      tables: view.tables,
      setup: () => setup,
      report: (error) => throw error,
    );
    String cell(BridgeField column, BridgeRow row) {
      if (data == null) return _cell(column, row);
      if (column.id == tableColumn) return escaped(data.nameOf(row.table));
      final native = data.fieldIn(row, column);
      return native == null ? '' : _cell(native, row);
    }

    try {
      final wide = columns.length > 6;
      out.write('<table><thead><tr>');
      for (final field in wide ? columns.take(1) : columns) {
        out.write('<th scope="col">${escaped(field.name)}</th>');
      }
      out.write('</tr></thead><tbody>');
      var index = 0;
      RowGroup? prior;
      await for (final row in rows.all()) {
        if (index % 200 == 0) {
          progress?.call('Preparing Table row ${index + 1}…');
          await Future<void>.delayed(Duration.zero);
        }
        final group = rows.groupAt(index++);
        if (group != null && group != prior) {
          prior = group;
          final label = [
            groupName(
              grouped!,
              group.group,
              days: days,
              numbers: numbers,
              unit: groupUnitOf(tab),
            ),
            if (group.sub != null)
              groupName(
                split!,
                group.sub!,
                days: days,
                numbers: numbers,
                unit: groupUnitOf(tab),
              ),
          ].join(' / ');
          out.write(
            '<tr class="group"><th colspan="${wide ? 1 : columns.length}">${escaped(label)}</th></tr>',
          );
        }
        out.write('<tr><td>${cell(columns.first, row)}');
        for (final column in columns.skip(1)) {
          out.write(
            wide ? '<br><b>${escaped(column.name)}</b>  ' : '</td><td>',
          );
          out.write(cell(column, row));
        }
        out.write('</td></tr>');
        if (row.page) include?.call(row.table ?? block, row.id);
      }
      if (tab.totals.isNotEmpty) {
        out.write('<tr><th colspan="${wide ? 1 : columns.length}">');
        for (final field in columns) {
          final set = tab.totals
              .where((set) => set.field == field.id)
              .firstOrNull;
          if (set == null) continue;
          final value = totalText(
            field,
            set.total,
            rows.totals[field.id],
            numbers,
            mixesCurrencies: data?.mixesCurrencies(field.id) ?? false,
          );
          out.write(
            '${escaped(field.name)} ${totalName(set.total)} ${escaped(value)}  ',
          );
        }
        out.write('</th></tr>');
      }
      out.write('</tbody></table>');
      if (rows.incomplete || joined?.incomplete == true) {
        html.box('Some Table data is unavailable.');
      }
    } finally {
      rows.dispose();
    }
  }
}
