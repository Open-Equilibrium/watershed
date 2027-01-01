import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../agent/session_menus.dart';
import '../controls.dart';
import '../rust/third_party/liquid_core.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../search_menu.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_tokens.dart';
import 'automations.dart' show DialogHeader;
import 'lookup.dart';
import 'page_delete.dart';
import 'page_icon.dart';
import 'workspace_state.dart';

Future<void> showTemplatePicker(
  BuildContext context,
  WorkspaceState state, {
  required String area,
  String? parent,
}) => showDialog<void>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => TemplatePicker(state: state, area: area, parent: parent),
);

class const TemplatePicker({
  super.key,
  required final WorkspaceState state,
  required final String area,
  final String? parent,
}) extends StatefulWidget {
  @override
  State<TemplatePicker> createState() => _TemplatePickerState();
}

class _TemplatePickerState() extends State<TemplatePicker> with FocusOnOpen {
  @override
  final initialFocus = FocusNode(debugLabel: 'Template search');
  late String _area = widget.area;
  String? _chosen;
  var _query = '';
  var _removedShown = false;

  WorkspaceState get _state => widget.state;

  List<(String, List<TemplateEntry>)> get _groups {
    final typed = _query.trim().toLowerCase();
    List<TemplateEntry> found(List<TemplateEntry> entries) => [
      for (final entry in entries)
        if (titled(entry.title).toLowerCase().contains(typed)) entry,
    ];
    return [
      for (final (name, entries) in [
        ('Yours', found(_state.templates.own)),
        ('From Liquid', found(_state.templates.shipped)),
        if (_removedShown) ('Removed', found(_state.templates.removed)),
      ])
        if (entries.isNotEmpty) (name, entries),
    ];
  }

  void _move(List<TemplateEntry> entries, TemplateEntry? chosen, int by) {
    if (chosen == null) return;
    final next = (entries.indexOf(chosen) + by).clamp(0, entries.length - 1);
    setState(() => _chosen = entries[next].id);
  }

  void _finish(Future<void> Function() work) {
    Navigator.of(context).pop();
    unawaited(work());
  }

  void _use(TemplateEntry entry) => entry.removed
      ? unawaited(_state.templates.bringBack(entry))
      : _finish(
          () => _state.templates.make(
            _area,
            entry,
            parent: _area == widget.area ? widget.parent : null,
          ),
        );

  Future<void> _delete(TemplateEntry entry) async {
    final area = entry.area;
    final gone = area == null
        ? await _state.templates.remove(entry)
        : await deletePageAsked(context, _state, area, entry.id);
    if (gone && mounted && (ModalRoute.of(context)?.isCurrent ?? false)) {
      Navigator.of(context).pop();
    }
  }

  List<RowAction?> _actions(TemplateEntry entry) => [
    RowAction(
      'Edit template',
      () => _finish(() => _state.templates.edit(entry, _area)),
    ),
    if (entry.area != null)
      RowAction(
        'Duplicate',
        () => _finish(() => _state.duplicatePage(entry.id)),
      ),
    null,
    RowAction(
      entry.area == null ? 'Delete' : 'Move to Trash',
      () => unawaited(_delete(entry)),
      danger: true,
    ),
  ];

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _state.templates.changed,
    builder: (context, _) {
      final ws = context.ws;
      final groups = _groups;
      final entries = [for (final (_, entries) in groups) ...entries];
      final chosen =
          entries.where((entry) => entry.id == _chosen).firstOrNull ??
          entries.firstOrNull;
      return CallbackShortcuts(
        bindings: {escapeKey: () => Navigator.of(context).pop()},
        child: Dialog(
          key: const Key('template picker'),
          backgroundColor: Colors.transparent,
          elevation: 0,
          child: FloatingPanel(
            dialog: true,
            constraints: const BoxConstraints(maxWidth: 480, maxHeight: 492),
            child: Material(
              type: .transparency,
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  DialogHeader(
                    title: const Text('New Page from template'),
                    actions: const [],
                    onClose: () => Navigator.of(context).pop(),
                  ),
                  _find(ws, entries, chosen),
                  Expanded(
                    child: entries.isEmpty
                        ? Center(
                            child: Text(
                              'No template found',
                              style: uiStyle(ws.textMuted),
                            ),
                          )
                        : _list(ws, groups, chosen),
                  ),
                  _foot(ws),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );

  Widget _find(
    WsPalette ws,
    List<TemplateEntry> entries,
    TemplateEntry? chosen,
  ) => Padding(
    padding: const .all(WsMetrics.space3),
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(.arrowDown): () => _move(entries, chosen, 1),
        const SingleActivator(.arrowUp): () => _move(entries, chosen, -1),
        for (final keys in const [
          SingleActivator(.contextMenu),
          SingleActivator(.f10, shift: true),
        ])
          keys: () => _menuOf(chosen?.id).currentState?.openBelow(),
      },
      child: SearchField(
        field: const Key('template search'),
        hint: 'Find a template',
        focusNode: initialFocus,
        onChanged: (text) => setState(() => _query = text),
        onSubmitted: (_) => chosen == null ? null : _use(chosen),
      ),
    ),
  );

  Widget _list(
    WsPalette ws,
    List<(String, List<TemplateEntry>)> groups,
    TemplateEntry? chosen,
  ) => ListView(
    padding: const .symmetric(horizontal: WsMetrics.space3),
    children: [
      for (final (name, entries) in groups) ...[
        Padding(
          padding: const .fromLTRB(
            WsMetrics.space3,
            WsMetrics.space3,
            WsMetrics.space3,
            WsMetrics.space1,
          ),
          child: Text(
            name,
            style: smallStyle(ws.textMuted, WsMetrics.fwSemibold),
          ),
        ),
        for (final entry in entries)
          _Entry(
            key: ValueKey('pick ${entry.id}'),
            entry: entry,
            chosen: entry.id == chosen?.id,
            onUse: () => _use(entry),
            actions: _actions(entry),
          ),
      ],
    ],
  );

  Widget _foot(WsPalette ws) => Padding(
    padding: const .all(WsMetrics.space3),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        if (_state.templates.removed.isNotEmpty)
          GhostButton(
            key: const Key('show removed'),
            label: _removedShown ? 'Hide removed' : 'Show removed',
            onPressed: () => setState(() => _removedShown = !_removedShown),
          ),
        const Spacer(),
        Text('in', style: compactStyle(ws.textMuted)),
        Token(
          name: 'template area',
          label: titled(_state.areas.value.byId(_area)?.name),
          reference: true,
          choices: [
            for (final area in _state.areas.value)
              (
                titled(area.name),
                area.id == _area,
                () => setState(() => _area = area.id),
              ),
          ],
        ),
      ],
    ),
  );
}

GlobalKey<RowMenuState> _menuOf(String? template) =>
    GlobalObjectKey<RowMenuState>(template ?? '');

class const _Entry({
  super.key,
  required final TemplateEntry entry,
  required final bool chosen,
  required final VoidCallback onUse,
  required final List<RowAction?> actions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => entry.removed
      ? _row(
          context,
          Text('Bring back', style: compactStyle(context.ws.textMuted)),
        )
      : RowMenu(
          key: _menuOf(entry.id),
          actions: actions,
          marked: chosen,
          builder: (context, menu, _) => _row(context, menu),
        );

  Widget _row(BuildContext context, Widget end) {
    final ws = context.ws;
    return InkButton(
      selected: chosen,
      borderRadius: .circular(WsMetrics.radius),
      onTap: onUse,
      child: Container(
        height: WsMetrics.rowMenu,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: roundedBox(chosen ? ws.glassHighlight : null),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            PageIcon(entry.icon, color: ws.textMuted),
            Expanded(child: OneLine(titled(entry.title), uiStyle(ws.text))),
            end,
          ],
        ),
      ),
    );
  }
}
