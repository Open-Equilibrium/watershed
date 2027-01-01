import '../rust/third_party/liquid_core.dart';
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
    (await state.read(query(.tables))).tables,
    page: page,
  );
  final found = <Suggestion>[];
  final linkTargets = <String, List<Suggestion>>{};
  for (final table in tables.take(50)) {
    final database = (await state.read(query(.database, block: table.id)))
        .database;
    for (final field in database?.fields ?? const []) {
      final name = '${table.name}.${field.name}';
      final token = '{${table.id}.${field.id}}';
      found.add(suggestReference(name, state.tablePath(table), token));
      final target = field.link;
      if (field.kind != FieldKind.link || target == null) continue;
      final shown = (await state.read(query(.database, block: target)))
          .database;
      if (shown != null) {
        linkTargets[token] = linkedSuggestions(shown);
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
          suggestReference(name, 'Column', '{${source.id}.${column.id}}'),
        );
      }
    } on Object catch (_) {}
  }
  for (final (page, view) in await state.viewsOfPages()) {
    final title = titled(view.title);
    if (view.kind == .chart) {
      found.add(suggestReference(title, 'Chart', '{$page.${view.block}}'));
    } else if (view.kind == .calculation && view.block != except) {
      final lines = (await state.read(
        query(.calculation, page: page, block: view.block),
      )).lines;
      for (final line in lines) {
        if (line.label.isEmpty || line.style == .heading) {
          continue;
        }
        final name = '$title.${line.label}';
        found.add(
          suggestReference(name, 'Line', '{$page.${view.block}.${line.id}}'),
        );
      }
    }
  }
  return (names: found, links: linkTargets);
}

Future<List<Suggestion>> sectionNames(WorkspaceState state, String page) async {
  final (:names, :links) = await loadFormulaReferences(state, page: page);
  Suggestion entry(String name, String detail, String token) {
    final quote =
        const {'TRUE', 'FALSE', 'ABOVE'}.contains(name.toUpperCase()) ||
        double.tryParse(name) != null ||
        RegExp(r'[^\p{L}\p{N}_. ]', unicode: true).hasMatch(name);
    return suggestReference(
      quote ? "'${name.replaceAll("'", "''")}'" : name,
      detail,
      token,
      local: true,
    );
  }

  return [
    for (final item in names) ...[
      entry(item.name, item.detail, item.reference!.token),
      for (final field in links[item.reference!.token] ?? const <Suggestion>[])
        entry(
          '${item.name}.${field.name}',
          item.detail,
          '${item.reference!.token}.${field.reference!.token}',
        ),
    ],
    for (final name in formulaFunctions) Suggestion(name, 'Function'),
  ];
}
