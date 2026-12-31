import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show joinedWithAnd;
import '../rust/api/workspace.dart';
import '../under_key.dart';
import 'lookup.dart';
import 'table_view_parts.dart';
import 'workspace_state.dart';

Future<bool> deletePageAsked(
  BuildContext context,
  WorkspaceState state,
  String area,
  String page,
) => _ask(context, state, area: area, page: page);

Future<void> deleteTableAsked(
  BuildContext context,
  WorkspaceState state,
  BridgeTable table,
) async {
  if (table.app == null) await _ask(context, state, table: table);
}

Future<bool> _ask(
  BuildContext context,
  WorkspaceState state, {
  String? area,
  String? page,
  BridgeTable? table,
}) async {
  final entry = area == null ? null : state.pages(area).value.byId(page);
  final what = table != null
      ? 'Table'
      : entry?.template == true
      ? 'template'
      : 'Page';
  final name = titled(entry?.title ?? table?.name);
  return askToDelete<BridgeDeletion>(
    context,
    title: (_) => 'Delete the $what “$name”?',
    action: 'Delete $what',
    what: 'the $what',
    onError: state.readFailed,
    read: () async =>
        (await state.read(query(.tablesTaken, page: page, block: table?.id)))
            .deletion!,
    asks: (loss) =>
        loss.pages.length > 1 ||
        loss.tables.any(
          (t) =>
              t.id != table?.id ||
              t.shown.isNotEmpty ||
              t.dependents.isNotEmpty,
        ),
    lines: (loss) => [
      if (loss.pages.length - 1 case final subpages && > 0)
        'Its $subpages ${subpages == 1 ? 'subpage goes' : 'subpages go'} with it.',
      for (final t in loss.tables) ...[
        t.id == table?.id
            ? 'Its ${rowCount(t.rows)} ${t.rows == 1 ? 'goes' : 'go'} with it${t.written == 0 ? '' : ', ${t.written} of them with a Page'}.'
            : '${titled(t.name)} goes with it, with ${rowCount(t.rows)}.',
        if (t.shown.isNotEmpty)
          '${joinedWithAnd(t.shown.map(titled).toList())} ${t.shown.length == 1 ? 'shows' : 'show'} it too and will say that it was deleted.',
      ],
    ],
    uses: (loss) => [for (final t in loss.tables) ...t.dependents],
    end: 'Undo or History brings everything back.',
    delete: (loss) {
      final named = [...loss.pages, for (final t in loss.tables) t.id];
      return table == null
          ? state.deletePage(area!, page!, named)
          : state.deleteTable(table.id, named);
    },
  );
}

Future<bool> askToDelete<T>(
  BuildContext context, {
  required String Function(T? read) title,
  required String action,
  required String what,
  required void Function(Object error) onError,
  required Future<T> Function() read,
  required bool Function(T read) asks,
  required List<String> Function(T read) lines,
  required List<BridgeDependent> Function(T read) uses,
  required Future<bool> Function(T read) delete,
  String? end,
}) async {
  final overlay = Navigator.of(context, rootNavigator: true).overlay!;
  for (var changed = false; ; changed = true) {
    final load = read()..ignore();
    final confirmed = await underKey(
      true,
      now: () => overlay.mounted,
      write: () => showDialog<bool>(
        context: overlay.context,
        builder: (_) => LoadedDialog(
          title: title(null),
          onError: onError,
          load: load,
          settle: (read) => changed || asks(read) ? null : true,
          builder: (context, read) {
            Widget line(String text) =>
                Text(text, style: DangerDialog.text(context));
            return DangerDialog(
              title: title(read),
              action: action,
              children: [
                if (changed)
                  line(
                    'What will be deleted has changed. Check the list again.',
                  ),
                ...lines(read).map(line),
                if (uses(read).isNotEmpty)
                  DependentsList(uses(read), deleting: what),
                if (end != null) line(end),
              ],
            );
          },
        ),
      ),
    );
    if (confirmed != true) return false;
    if (await delete(await load)) return true;
  }
}
