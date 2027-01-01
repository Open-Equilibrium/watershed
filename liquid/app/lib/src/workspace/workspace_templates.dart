import 'dart:async';

import 'package:flutter/foundation.dart';

import '../format.dart' show joinedWithAnd, plural;
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import 'lookup.dart';
import 'workspace_state.dart';

typedef TemplatePart = ({
  String id,
  String title,
  String icon,
  bool table,
  int depth,
});

class WorkspaceTemplates(final WorkspaceState _state) {
  final fromLiquid = ValueNotifier<List<TemplateEntry>>(const []);

  Listenable get changed => .merge([
    _state.areas,
    fromLiquid,
    for (final area in _state.areas.value) _state.pages(area.id),
  ]);

  Future<void> read() async {
    final read = await _state.workspace.templates();
    if (_state.closed) return;
    fromLiquid.value = [
      for (final entry in read)
        if (entry.area == null) entry,
    ];
  }

  List<TemplateEntry> _under(bool Function(String? parent) shown) => _sorted([
    for (final area in _state.areas.value)
      for (final page in _state.pages(area.id).value)
        if (page.template && shown(page.parent))
          TemplateEntry(
            id: page.id,
            title: page.title,
            icon: page.icon,
            area: area.id,
            removed: false,
          ),
  ]);

  List<TemplateEntry> get own => _under((parent) => parent == null);

  List<TemplateEntry> usableIn(String? template) => [
    if (template != null) ..._under((parent) => parent == template),
    ...listed,
  ];

  List<TemplateEntry> get shipped => _sorted([
    for (final entry in fromLiquid.value)
      if (!entry.removed) entry,
  ]);

  List<TemplateEntry> get removed => _sorted([
    for (final entry in fromLiquid.value)
      if (entry.removed) entry,
  ]);

  List<TemplateEntry> get listed => _sorted([...own, ...shipped]);

  static List<TemplateEntry> _sorted(List<TemplateEntry> entries) => entries
    ..sort((a, b) => a.title.toLowerCase().compareTo(b.title.toLowerCase()));

  String? holding(String area, String? page) {
    final tree = {
      for (final known in _state.pages(area).value) known.id: known,
    };
    for (var at = tree[page]; at != null; at = tree[at.parent]) {
      if (at.template) return at.id;
    }
    final table = page == null ? null : _state.rowPages[page]?.table;
    return _state.tables.value.byId(table)?.template;
  }

  List<String> around(String area, String? page) {
    final pages = _state.pages(area).value;
    final found = <String>[];
    var at = holding(area, page);
    while (at != null && !found.contains(at)) {
      found.add(at);
      final parent = pages.byId(at)?.parent;
      at = parent == null ? null : holding(area, parent);
    }
    return found;
  }

  Iterable<TemplatePart> parts(
    String area,
    String template, [
    int depth = 0,
  ]) sync* {
    final page = _state.pages(area).value.byId(template);
    if (page != null) {
      yield (
        id: page.id,
        title: page.title,
        icon: page.icon,
        table: false,
        depth: depth,
      );
      for (final place in _state.placements(area)) {
        if (place.parent == template && place.row == null) {
          yield* parts(area, place.id, depth + 1);
        }
      }
    } else if (_state.tables.value.byId(template) case final table?) {
      yield (
        id: table.id,
        title: table.name,
        icon: table.icon,
        table: true,
        depth: depth,
      );
    }
  }

  String? holdingPage(String page) => switch (_state.areaOfPage(page)) {
    final area? => holding(area, page),
    null => null,
  };

  List<BridgeTable> offered(Iterable<BridgeTable> tables, {String? page}) {
    final area = page == null ? null : _state.areaOfPage(page);
    final templates = area == null ? const <String>[] : around(area, page);
    return [
      for (final table in tables)
        if (table.template == null || templates.contains(table.template)) table,
    ];
  }

  Future<BridgeTemplatePreview?> _preview(String template) => _state.workspace
      .templatePreview(template: template)
      .then<BridgeTemplatePreview?>((read) => read, onError: (_) => null);

  Future<void> make(
    String area,
    TemplateEntry template, {
    String? parent,
  }) async {
    final preview = _preview(template.id);
    final made = await _state.makePage(
      area,
      (id) => mutation(
        .createPageFrom,
        area: area,
        parent: parent,
        template: template.id,
        id: id,
      ),
      refused: 'Liquid did not make a Page from this template',
    );
    if (made == null) return;
    final brought = _brought(await preview);
    _tell(
      'Made “${titled(template.title)}”'
      '${brought.isEmpty ? '' : ' with ${joinedWithAnd(brought)}'}',
      made,
    );
  }

  void _tell(String done, BridgeApplied applied) => _state.inform(
    done,
    undo: () => unawaited(_state.revertChanges([applied.action])),
  );

  static List<String> _brought(BridgeTemplatePreview? preview) => [
    if (preview != null) ...[
      if (preview.tables.isNotEmpty) plural(preview.tables.length, 'Table'),
      if (preview.templates.isNotEmpty)
        plural(preview.templates.length, 'template'),
      if (preview.automations.isNotEmpty)
        plural(preview.automations.length, 'Automation'),
    ],
  ];

  static String _kept(BridgeTemplatePreview preview) {
    String named(Set<String> names) {
      final shown = names.length > 3 ? 2 : names.length;
      return joinedWithAnd([
        for (final name in names.take(shown)) '“${titled(name)}”',
        if (names.length > shown) '${names.length - shown} more',
      ]);
    }

    final BridgeTemplatePreview(:pages, :templates, :automations) = preview;
    final own = {
      for (final table in preview.tables) table.name,
      ...preview.apps,
    };
    final shared = {...preview.shared};
    final each = [
      if (own.isNotEmpty)
        'gets its own ${named(own)}'
            '${preview.tables.isEmpty ? '' : ' without the rows'}',
      if (shared.isNotEmpty) 'uses the same ${named(shared)}',
    ];
    final along = [
      if (templates.isNotEmpty) plural(templates.length, 'template'),
      if (automations.isNotEmpty) plural(automations.length, 'Automation'),
    ];
    return [
      if (pages.isNotEmpty)
        ' with the ${pages.length == 1 ? 'Page' : '${pages.length} Pages'} '
            'inside',
      if (each.isNotEmpty) ': each new Page ${each.join(' and ')}',
      if (along.isNotEmpty)
        '; ${joinedWithAnd(along)} '
            '${templates.length + automations.length == 1 ? 'comes' : 'come'} '
            'along',
      if (automations.isNotEmpty)
        templates.isEmpty ? ', switched off' : ', Automations switched off',
    ].join();
  }

  Future<void> save(String page) async {
    final area = _state.areaOfPage(page);
    if (area == null) return;
    final title = titled(_state.titleOf(page));
    final saved = await _state.makePage(
      area,
      (id) => mutation(.duplicatePage, page: page, on: true, id: id),
      refused: 'Liquid did not save this Page as a template',
    );
    if (saved == null) return;
    final kept = await _preview(saved.page!);
    _tell(
      'Saved “$title” as a template${kept == null ? '' : _kept(kept)}',
      saved,
    );
  }

  Future<void> edit(TemplateEntry template, String area) async {
    if (template.area case final own?) {
      _state.open.value = OpenPage(own, template.id);
      return;
    }
    await _state.makePage(
      area,
      (id) =>
          mutation(.editTemplate, template: template.id, area: area, id: id),
      refused: 'Liquid did not open this template for editing',
    );
  }

  Future<bool> remove(TemplateEntry template) async {
    final removed = await _setRemoved(template, true);
    if (removed == null) return false;
    _tell('Deleted the template “${titled(template.title)}”', removed);
    return true;
  }

  Future<void> bringBack(TemplateEntry template) =>
      _setRemoved(template, false);

  Future<BridgeApplied?> _setRemoved(TemplateEntry template, bool removed) =>
      _apply(mutation(.setTemplateRemoved, template: template.id, on: removed));

  Future<void> nameFor(String table, String? template) =>
      _apply(mutation(.setPageTemplate, block: table, template: template));

  Future<void> leaveAutomationsOff(String page) =>
      _apply(mutation(.leaveAutomationsOff, page: page));

  Future<BridgeApplied?> _apply(BridgeMutation change) async {
    try {
      return await _state.track(_state.apply(change));
    } on Object {
      return null;
    }
  }

  void dispose() => fromLiquid.dispose();
}
