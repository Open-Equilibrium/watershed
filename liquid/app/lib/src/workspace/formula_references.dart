import '../rust/api/calculation.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'formula_text.dart';
import 'link_cells.dart';
import 'lookup.dart';
import 'source_kind.dart';
import 'workspace_state.dart';

typedef FormulaReferences = ({
  List<Suggestion> names,
  Map<String, List<Suggestion>> links,
});

Future<FormulaReferences> loadFormulaReferences(
  WorkspaceState state, {
  required String page,
  String? except,
}) async {
  final tables = state.templates.offered(
    (await state.read(query(BridgeQueryKind.tables))).tables,
    page: page,
  );
  final found = <Suggestion>[];
  final linkTargets = <String, List<Suggestion>>{};
  for (final table in tables.take(50)) {
    final database = (await state.read(
      query(BridgeQueryKind.database, block: table.id),
    )).database;
    for (final field in database?.fields ?? const []) {
      final name = '${table.name}.${field.name}';
      found.add(
        Suggestion(
          name,
          'Field',
          reference: Reference('{${table.id}.${field.id}}', name),
        ),
      );
      final target = field.link;
      if (field.kind != BridgeFieldKind.link || target == null) continue;
      final shown = (await state.read(
        query(BridgeQueryKind.database, block: target),
      )).database;
      if (shown != null) {
        linkTargets['{${table.id}.${field.id}}'] = linkedSuggestions(shown);
      }
    }
  }
  final sources = [
    for (final area in state.areas.value)
      for (final source in state.sources(area.id).value)
        if (tabular(source)) source,
  ].take(50);
  for (final source in sources) {
    try {
      final file = await state.workspace.sourceFile(
        sourceId: source.id,
        inside: '',
      );
      for (final column in file.columns) {
        final name = '${source.name}.${column.name}';
        found.add(
          Suggestion(
            name,
            'Column',
            reference: Reference('{${source.id}.${column.id}}', name),
          ),
        );
      }
    } on Object catch (_) {}
  }
  for (final (page, view) in await state.viewsOfPages()) {
    final title = titled(view.title);
    if (view.kind == BridgeBlockKind.chart) {
      found.add(
        Suggestion(
          title,
          'Chart',
          reference: Reference('{$page.${view.block}}', title),
        ),
      );
    } else if (view.kind == BridgeBlockKind.calculation &&
        view.block != except) {
      final lines = (await state.read(
        query(BridgeQueryKind.calculation, page: page, block: view.block),
      )).lines;
      for (final line in lines) {
        if (line.label.isEmpty || line.style == BridgeLineStyle.heading) {
          continue;
        }
        final name = '$title.${line.label}';
        found.add(
          Suggestion(
            name,
            'Line',
            reference: Reference('{$page.${view.block}.${line.id}}', name),
          ),
        );
      }
    }
  }
  return (names: found, links: linkTargets);
}
