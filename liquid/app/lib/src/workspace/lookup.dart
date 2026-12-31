import '../rust/api/database.dart';
import '../rust/api/source.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import 'explorer.dart' show untitled;

String titled(String? name) => name == null || name.isEmpty ? untitled : name;

String andMore(String title, int rows) =>
    rows < 2 ? title : '$title and ${rows - 1} more';

extension OptionLookup on Iterable<BridgeOption> {
  BridgeOption? byId(String? id) =>
      where((option) => option.id == id).firstOrNull;
}

extension FieldById on Iterable<BridgeField> {
  BridgeField? byId(String? id) => where((field) => field.id == id).firstOrNull;
}

extension HistoryField on FieldKind {
  FieldKind get valueKind => switch (this) {
    .createdBy || .editedBy => .text,
    .createdTime || .editedTime => .date,
    _ => this,
  };

  bool get fromHistory => this != valueKind;
}

extension TitleField on List<BridgeField> {
  BridgeField? get title =>
      where((field) => field.kind != .id && !field.kind.fromHistory)
          .firstOrNull;

  List<BridgeField> get besideTitle {
    final named = title?.id;
    return [
      for (final field in this)
        if (field.id != named) field,
    ];
  }
}

extension TableById on Iterable<BridgeTable> {
  BridgeTable? byId(String? id) => where((table) => table.id == id).firstOrNull;
}

extension TabById on Iterable<BridgeTab> {
  BridgeTab? byId(String? id) => where((tab) => tab.id == id).firstOrNull;
}

extension PageById on Iterable<BridgePage> {
  BridgePage? byId(String? id) => where((page) => page.id == id).firstOrNull;
}

extension TemplateById on Iterable<TemplateEntry> {
  TemplateEntry? byId(String? id) =>
      where((template) => template.id == id).firstOrNull;
}

extension AreaById on Iterable<BridgeArea> {
  BridgeArea? byId(String? id) => where((area) => area.id == id).firstOrNull;
}

extension SourceById on Iterable<BridgeSource> {
  BridgeSource? byId(String? id) =>
      where((source) => source.id == id).firstOrNull;
}

extension SourceTabById on Iterable<BridgeSourceTab> {
  BridgeSourceTab? byId(String? id) => where((tab) => tab.id == id).firstOrNull;
}
