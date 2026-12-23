import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/media_type.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';
import 'page_kit.dart';

export 'page_kit.dart' hide PageKit;

const _appUi = """
import { Text } from "liquid:app";

export default function View() {
  return <Text>Ready</Text>;
}
""";

class CoreKit({super.statusBar}) extends PageKit {
  late CoreWorkspace core;
  final _ids = <String, String>{};
  final _made = Map<TablePart, String>.identity();

  String id(String name) => _ids[name]!;

  @override
  LiquidWorkspace connect(Map<String, String> device) {
    SectionMarkdown.read = (text, ours) =>
        pastedMarkdown(text: text, ours: ours);
    SectionMarkdown.write = (paragraphs) => markdownOf(paragraphs: paragraphs);
    _ids.clear();
    _made.clear();
    core = CoreWorkspace();
    addTearDown(core.dispose);
    for (final MapEntry(:key, :value) in device.entries) {
      core.now((bridge) => bridge.remember(key: key, value: value));
    }
    return core.bridge;
  }

  @override
  Future<void> add(List<Part> parts) async {
    String? after;
    for (final part in parts) {
      after = switch (part) {
        TextPart() => _addText(part, after),
        TablePart() => _addTable(part, after),
        CodePart(:final code) => _addCode(code, after),
        MediaPart() => _addMedia(part, after),
        AppPart() => _addApp(part, after),
        _ => throw UnimplementedError('$part on the real core'),
      };
    }
    core.applied.clear();
    core.asked.clear();
  }

  BridgeApplied change(BridgeMutation mutation) =>
      core.now((bridge) => bridge.apply(mutation: mutation));

  void renameView(BridgeApplied added, String name) =>
      change(mutation(.renameView, page: page, view: added.view, text: name));

  String _addText(TextPart part, String? after) {
    final added = change(
      mutation(.addSection, page: page, after: after, text: part.text),
    );
    if (part.style != .paragraph) {
      change(
        mutation(
          .editSection,
          page: page,
          block: added.block,
          edits: [
            edit(.style, at: 0, style: part.style),
            for (final end in '\n'.allMatches(part.text))
              edit(.style, at: end.start + 1, style: part.style),
          ],
        ),
      );
    }
    return added.view!;
  }

  String _addCode(String code, String? after) {
    final section = change(
      mutation(.addSection, page: page, after: after, text: ''),
    );
    final made = change(
      mutation(.turnIntoCode, page: page, view: section.view),
    );
    change(mutation(.editText, page: page, block: made.block, text: code));
    return made.view!;
  }

  String _addMedia(MediaPart part, String? after) => change(
    mutation(
      .addMediaBlock,
      page: page,
      after: after,
      text: part.name,
      mediaType: mediaTypeOf(part.name),
      attachment: core.now((bridge) => bridge.addBytes(bytes: part.bytes)),
    ),
  ).view!;

  String _addApp(AppPart part, String? after) {
    core.person({
      'CreateApp': {
        'page': page,
        'after': after,
        'name': part.name,
        'entry': 'app.ts',
        'files': {'app.ts': _appCode(part.actions), 'ui.tsx': _appUi},
      },
    });
    final views = core.viewsOf(page);
    return views[after == null
            ? 0
            : views.indexWhere((view) => view.id == after) + 1]
        .id;
  }

  static String _appCode(List<BridgeAppAction> actions) =>
      """
import { action, app } from "liquid:app";

export default app({
  actions: {
${[for (final BridgeAppAction(:name, :description) in actions) '    $name: action({ description: "$description", args: {} }, () => {}),'].join('\n')}
  },
});
""";

  String _addTable(TablePart part, String? after) {
    if (_made[part] case final table?) {
      return change(
        mutation(
          .duplicateTable,
          page: page,
          after: after,
          block: table,
          text: 'Expenses',
        ),
      ).view!;
    }
    final added = change(
      mutation(.addDatabaseBlock, page: page, after: after, text: 'Expenses'),
    );
    final table = added.block!;
    _made[part] = table;
    final ids = _setFields(table, part.fields);
    for (final row in part.rows) {
      ids[row.id] = core.person({
        'AddRow': {
          'block': table,
          'place': 'Last',
          'cells': [
            for (final BridgeFieldCell(:field, :value) in row.cells)
              [ids[field], _cell(value, ids)],
          ],
        },
      })!;
    }
    ids.forEach((name, id) => _ids.putIfAbsent(name, () => id));
    return added.view!;
  }

  static Object _cell(BridgeCell cell, Map<String, String> ids) =>
      switch (cell.kind) {
        .empty => 'Empty',
        .text => {'Text': cell.text},
        .number => {'Number': cell.number},
        .select => {'Select': ids[cell.text]},
        .date => {'Date': cell.text},
        .checkbox => {'Checkbox': cell.checked},
        _ => throw UnimplementedError('$cell on the real core'),
      };

  Map<String, String> _setFields(String table, List<BridgeField> fields) {
    final ids = <String, String>{};
    if (fields.isEmpty) return ids;
    final first = core.ask(.database, block: table).database!.fields;
    for (final field in first.skip(1)) {
      change(mutation(.removeField, block: table, field: field.id));
    }
    for (final (index, field) in fields.indexed) {
      final String made;
      if (index == 0) {
        made = first.first.id;
        if (first.first.name != field.name) {
          change(
            mutation(.renameField, block: table, field: made, text: field.name),
          );
        }
      } else {
        made = change(
          mutation(
            .addField,
            block: table,
            last: true,
            text: field.name,
            fieldKind: field.kind,
          ),
        ).field!;
      }
      ids[field.id] = made;
      if (field.formula.isNotEmpty) {
        change(
          mutation(
            .setFieldFormula,
            block: table,
            field: made,
            text: field.formula,
          ),
        );
      }
      for (final option in field.options) {
        ids[option.id] = change(
          mutation(
            .addOption,
            block: table,
            field: made,
            text: option.name,
            color: option.color,
          ),
        ).option!;
      }
    }
    return ids;
  }

  @override
  Iterable<BridgeMutation> applied(BridgeMutationKind kind) =>
      core.applied.where((applied) => applied.kind == kind);

  @override
  List<String> get texts => core.sectionsOf(page).expand((it) => it).toList();

  @override
  String blockAt(int index) => core.viewsOf(page)[index].block;
}
