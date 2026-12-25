import 'dart:async';

import 'package:flutter/foundation.dart';

import '../format.dart' show joinedWithAnd, plural;
import '../rust/api/templates.dart';
import '../rust/api/workspace.dart';
import 'lookup.dart';
import 'workspace_state.dart';

const nothingCopied = BridgeCopied(pages: false, parts: []);

class WorkspaceTemplates(final WorkspaceState _state) {
  final fromLiquid = ValueNotifier<List<BridgeTemplateEntry>>(const []);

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

  List<BridgeTemplateEntry> _under(bool Function(String? parent) shown) =>
      _sorted([
        for (final area in _state.areas.value)
          for (final page in _state.pages(area.id).value)
            if (page.template && shown(page.parent))
              BridgeTemplateEntry(
                id: page.id,
                title: page.title,
                icon: page.icon,
                area: area.id,
                removed: false,
              ),
      ]);

  List<BridgeTemplateEntry> get own => _under((parent) => parent == null);

  List<BridgeTemplateEntry> usableIn(String? template) => [
    if (template != null) ..._under((parent) => parent == template),
    ...listed,
  ];

  List<BridgeTemplateEntry> get shipped => _sorted([
    for (final entry in fromLiquid.value)
      if (!entry.removed) entry,
  ]);

  List<BridgeTemplateEntry> get removed => _sorted([
    for (final entry in fromLiquid.value)
      if (entry.removed) entry,
  ]);

  List<BridgeTemplateEntry> get listed => _sorted([...own, ...shipped]);

  static List<BridgeTemplateEntry> _sorted(List<BridgeTemplateEntry> entries) =>
      entries..sort(
        (a, b) => a.title.toLowerCase().compareTo(b.title.toLowerCase()),
      );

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

  Future<void> make(
    String area,
    BridgeTemplateEntry template, {
    String? parent,
  }) async {
    final preview = _state.workspace
        .templatePreview(template: template.id)
        .then<BridgeTemplatePreview?>((read) => read, onError: (_) => null);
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
    if (made) _tell(await preview);
  }

  void _tell(BridgeTemplatePreview? preview) {
    if (preview == null) return;
    final brought = [
      if (preview.tables.isNotEmpty) plural(preview.tables.length, 'Table'),
      if (preview.templates.isNotEmpty)
        plural(preview.templates.length, 'template'),
      if (preview.automations.isNotEmpty)
        plural(preview.automations.length, 'Automation'),
    ];
    if (brought.isEmpty) return;
    _state.inform(
      'Made “${titled(preview.title)}” with ${joinedWithAnd(brought)}',
      undo: () => unawaited(_state.undo()),
    );
  }

  Future<void> save(String page, BridgeCopied copied) async {
    final area = _state.areaOfPage(page);
    if (area == null) return;
    await _state.makePage(
      area,
      (id) => mutation(
        .duplicatePage,
        page: page,
        on: true,
        copied: copied,
        id: id,
      ),
      refused: 'Liquid did not save this Page as a template',
    );
  }

  Future<void> edit(BridgeTemplateEntry template, String area) async {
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

  Future<void> remove(BridgeTemplateEntry template) async {
    if (!await _setRemoved(template, true)) return;
    _state.inform(
      'Deleted the template “${titled(template.title)}”',
      undo: () => unawaited(_state.undo()),
    );
  }

  Future<void> bringBack(BridgeTemplateEntry template) =>
      _setRemoved(template, false);

  Future<bool> _setRemoved(BridgeTemplateEntry template, bool removed) =>
      _apply(mutation(.setTemplateRemoved, template: template.id, on: removed));

  Future<void> change(String page, BridgeCopied copied) =>
      _apply(mutation(.setTemplateTables, page: page, copied: copied));

  Future<void> showOnRows(String table, String? template) =>
      _apply(mutation(.setPageTemplate, block: table, template: template));

  Future<void> startAgain(String table, List<String> rows) async {
    if (await _apply(mutation(.startPagesAgain, block: table, rows: rows))) {
      _state.inform(
        rows.length == 1
            ? 'The Page started again from its template'
            : 'The Pages started again from their template',
        undo: () => unawaited(_state.undo()),
      );
    }
  }

  Future<void> leaveAutomationsOff(String page) =>
      _apply(mutation(.leaveAutomationsOff, page: page));

  Future<bool> _apply(BridgeMutation change) async {
    try {
      await _state.track(_state.apply(change));
      return true;
    } on Object {
      return false;
    }
  }

  void dispose() => fromLiquid.dispose();
}
