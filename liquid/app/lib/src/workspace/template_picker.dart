import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../rust/api/templates.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_tokens.dart';
import 'automations.dart' show DialogHeader;
import 'lookup.dart';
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

class _TemplatePickerState() extends State<TemplatePicker> {
  final _search = FocusNode(debugLabel: 'Template search');
  late String _area = widget.area;
  String? _chosen;
  var _query = '';
  var _removedShown = false;

  WorkspaceState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    afterBuild(_search.requestFocus);
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  List<(String, List<BridgeTemplateEntry>)> get _groups {
    final typed = _query.trim().toLowerCase();
    List<BridgeTemplateEntry> found(List<BridgeTemplateEntry> entries) => [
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

  void _move(
    List<BridgeTemplateEntry> entries,
    BridgeTemplateEntry? chosen,
    int by,
  ) {
    if (chosen == null) return;
    final next = (entries.indexOf(chosen) + by).clamp(0, entries.length - 1);
    setState(() => _chosen = entries[next].id);
  }

  void _finish(Future<void> Function() work) {
    Navigator.of(context).pop();
    unawaited(work());
  }

  void _use(BridgeTemplateEntry entry) => entry.removed
      ? unawaited(_state.templates.bringBack(entry))
      : _finish(
          () => _state.templates.make(
            _area,
            entry,
            parent: _area == widget.area ? widget.parent : null,
          ),
        );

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
    List<BridgeTemplateEntry> entries,
    BridgeTemplateEntry? chosen,
  ) => Padding(
    padding: const .all(WsMetrics.space3),
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(.arrowDown): () => _move(entries, chosen, 1),
        const SingleActivator(.arrowUp): () => _move(entries, chosen, -1),
      },
      child: TextField(
        key: const Key('template search'),
        focusNode: _search,
        onChanged: (text) => setState(() => _query = text),
        onSubmitted: (_) => chosen == null ? null : _use(chosen),
        style: uiStyle(ws.text),
        decoration: InputDecoration(
          isDense: true,
          hintText: 'Find a template',
          prefixIcon: SmallIcon(LucideIcons.search, ws.textFaint),
          prefixIconConstraints: const BoxConstraints(minWidth: 28),
          border: OutlineInputBorder(borderRadius: .circular(WsMetrics.radius)),
        ),
      ),
    ),
  );

  Widget _list(
    WsPalette ws,
    List<(String, List<BridgeTemplateEntry>)> groups,
    BridgeTemplateEntry? chosen,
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
            onEdit: () => _finish(() => _state.templates.edit(entry, _area)),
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

class const _Entry({
  super.key,
  required final BridgeTemplateEntry entry,
  required final bool chosen,
  required final VoidCallback onUse,
  required final VoidCallback onEdit,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      selected: chosen,
      button: true,
      child: InkWell(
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
              if (entry.removed)
                Text('Bring back', style: compactStyle(ws.textMuted))
              else
                LiquidIconButton(
                  key: ValueKey('edit ${entry.id}'),
                  icon: LucideIcons.pencil,
                  tooltip: 'Edit template',
                  onPressed: onEdit,
                  size: WsMetrics.rowMenu,
                ),
            ],
          ),
        ),
      ),
    );
  }
}
