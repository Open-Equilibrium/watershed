import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show joinedWithAnd;
import '../rust/api/workspace.dart';
import 'lookup.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

Future<void> deletePageAsked(
  BuildContext context,
  WorkspaceState state,
  String area,
  String page,
) async {
  await _ask(context, state, area: area, page: page);
}

Future<void> deleteTableAsked(
  BuildContext context,
  WorkspaceState state,
  BridgeTable table,
) async {
  if (table.app == null) await _ask(context, state, table: table);
}

Future<void> _ask(
  BuildContext context,
  WorkspaceState state, {
  String? area,
  String? page,
  BridgeTable? table,
}) async {
  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  var changed = false;
  while (true) {
    if (!overlay.mounted) return;
    final entry = area == null ? null : state.pages(area).value.byId(page);
    final what = table != null
        ? 'Table'
        : entry?.template == true
        ? 'template'
        : 'Page';
    final title =
        'Delete the $what “${titled(entry?.title ?? state.tables.value.byId(table?.id)?.name)}”?';
    final load = state
        .read(query(.tablesTaken, page: page, block: table?.id))
        .then((answer) => answer.deletion!);
    final confirmed = await showDialog<bool>(
      context: overlay.context,
      builder: (_) => LoadedDialog(
        title: title,
        onError: state.readFailed,
        load: load,
        settle: (loss) =>
            changed ||
                loss.pages.length > 1 ||
                loss.tables.any(
                  (t) =>
                      t.id != table?.id ||
                      t.shown.isNotEmpty ||
                      t.dependents.isNotEmpty,
                )
            ? null
            : true,
        builder: (context, loss) {
          final subpages = loss.pages.length - 1;
          final uses = loss.tables.expand((t) => t.dependents).toList();
          Widget line(String text) =>
              Text(text, style: DangerDialog.text(context));
          return DangerDialog(
            title: title,
            action: 'Delete $what',
            children: [
              if (changed)
                line('What will be deleted has changed. Check the list again.'),
              if (subpages > 0)
                line(
                  'Its $subpages ${subpages == 1 ? 'subpage goes' : 'subpages go'} with it.',
                ),
              for (final t in loss.tables) ...[
                line(
                  t.id == table?.id
                      ? 'Its ${rowCount(t.rows)} ${t.rows == 1 ? 'goes' : 'go'} with it${t.written == 0 ? '' : ', ${t.written} of them with a Page'}.'
                      : '${titled(t.name)} goes with it, with ${rowCount(t.rows)}.',
                ),
                if (t.shown.isNotEmpty)
                  line(
                    '${joinedWithAnd(t.shown.map(titled).toList())} ${t.shown.length == 1 ? 'shows' : 'show'} it too and will say that it was deleted.',
                  ),
              ],
              if (uses.isNotEmpty) DependentsList(uses, deleting: 'the $what'),
              line('Undo or History brings everything back.'),
            ],
          );
        },
      ),
    );
    if (confirmed != true) return;
    final loss = await load;
    if (table == null
        ? await state.deletePage(area!, page!, loss)
        : await state.deleteTable(table.id, loss)) {
      return;
    }
    changed = true;
  }
}
