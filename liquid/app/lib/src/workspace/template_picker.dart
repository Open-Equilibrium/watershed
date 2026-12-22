import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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
import 'template_parts.dart';
import 'workspace_state.dart';

Future<void> showTemplatePicker(
  BuildContext context,
  WorkspaceState state, {
  required String area,
  String? parent,
  String? template,
}) => showDialog<void>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => TemplatePicker(
    state: state,
    area: area,
    parent: parent,
    template: template,
  ),
);

class TemplatePicker extends StatefulWidget {
  const TemplatePicker({
    super.key,
    required this.state,
    required this.area,
    this.parent,
    this.template,
  });

  final WorkspaceState state;
  final String area;
  final String? parent;
  final String? template;

  @override
  State<TemplatePicker> createState() => _TemplatePickerState();
}

class _TemplatePickerState extends State<TemplatePicker> {
  final _search = FocusNode(debugLabel: 'Template search');
  final _previews = <String, Future<BridgeTemplatePreview>>{};
  late String _area = widget.area;
  late String? _chosen = widget.template;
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

  void _move(List<BridgeTemplateEntry> entries, int by) {
    if (entries.isEmpty) return;
    final at = entries.indexWhere((entry) => entry.id == _chosen);
    final next = (at + by).clamp(0, entries.length - 1);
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
            constraints: const BoxConstraints(maxWidth: 920, maxHeight: 492),
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  DialogHeader(
                    title: const Text('New Page from template'),
                    actions: const [],
                    onClose: () => Navigator.of(context).pop(),
                  ),
                  Expanded(
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Container(
                          width: 272,
                          decoration: BoxDecoration(
                            border: BorderDirectional(
                              end: BorderSide(color: ws.border),
                            ),
                          ),
                          child: _list(ws, groups, entries, chosen),
                        ),
                        Expanded(
                          child: chosen == null
                              ? Center(
                                  child: Text(
                                    'No template found',
                                    style: uiStyle(ws.textMuted),
                                  ),
                                )
                              : _shown(ws, chosen),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );

  Widget _list(
    WsPalette ws,
    List<(String, List<BridgeTemplateEntry>)> groups,
    List<BridgeTemplateEntry> entries,
    BridgeTemplateEntry? chosen,
  ) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.all(WsMetrics.space3),
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowDown): () =>
                _move(entries, 1),
            const SingleActivator(LogicalKeyboardKey.arrowUp): () =>
                _move(entries, -1),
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
              prefixIcon: Icon(
                LucideIcons.search,
                size: WsMetrics.iconSm,
                color: ws.textFaint,
              ),
              prefixIconConstraints: const BoxConstraints(minWidth: 28),
              border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
              ),
            ),
          ),
        ),
      ),
      Expanded(
        child: ListView(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          children: [
            for (final (name, entries) in groups) ...[
              Padding(
                padding: const EdgeInsets.fromLTRB(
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
                  onChoose: () => setState(() => _chosen = entry.id),
                ),
            ],
          ],
        ),
      ),
      if (_state.templates.removed.isNotEmpty)
        Padding(
          padding: const EdgeInsets.all(WsMetrics.space3),
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            child: GhostButton(
              key: const Key('show removed'),
              label: _removedShown ? 'Hide removed' : 'Show removed',
              onPressed: () => setState(() => _removedShown = !_removedShown),
            ),
          ),
        ),
    ],
  );

  Widget _shown(WsPalette ws, BridgeTemplateEntry entry) => Padding(
    padding: const EdgeInsets.fromLTRB(
      WsMetrics.space7,
      WsMetrics.space5,
      WsMetrics.space7,
      WsMetrics.space5,
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space3,
      children: [
        Text(
          titled(entry.title),
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            color: ws.text,
            fontSize: WsMetrics.fsH2,
            height: WsMetrics.lhH2 / WsMetrics.fsH2,
            fontWeight: WsMetrics.fwBold,
          ),
        ),
        Expanded(
          child: entry.removed
              ? Text(
                  'You deleted this template, so it is not in your lists.',
                  style: uiStyle(ws.textMuted),
                )
              : _Preview(
                  key: ValueKey(entry.id),
                  preview: _previews[entry.id] ??= _state.workspace
                      .templatePreview(template: entry.id),
                ),
        ),
        _actions(ws, entry),
      ],
    ),
  );

  Widget _actions(WsPalette ws, BridgeTemplateEntry entry) => entry.removed
      ? Align(
          alignment: AlignmentDirectional.centerEnd,
          child: PrimaryButton(
            key: const Key('bring back template'),
            label: 'Bring back',
            onPressed: () => _use(entry),
          ),
        )
      : Row(
          spacing: WsMetrics.space3,
          children: [
            SecondaryButton(
              key: const Key('edit template'),
              label: 'Edit template',
              onPressed: () =>
                  _finish(() => _state.templates.edit(entry, _area)),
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
            PrimaryButton(
              key: const Key('make from template'),
              label: 'New Page',
              onPressed: () => _use(entry),
            ),
          ],
        );
}

class _Entry extends StatelessWidget {
  const _Entry({
    super.key,
    required this.entry,
    required this.chosen,
    required this.onChoose,
  });

  final BridgeTemplateEntry entry;
  final bool chosen;
  final VoidCallback onChoose;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      selected: chosen,
      button: true,
      child: InkWell(
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        onTap: onChoose,
        child: Container(
          height: WsMetrics.rowMenu,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          decoration: roundedBox(chosen ? ws.glassHighlight : null),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              PageIcon(entry.icon, color: ws.textMuted),
              Expanded(
                child: Text(
                  titled(entry.title),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: uiStyle(ws.text),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Preview extends StatelessWidget {
  const _Preview({super.key, required this.preview});

  final Future<BridgeTemplatePreview> preview;

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: preview,
    builder: (context, read) {
      final ws = context.ws;
      if (read.hasError) {
        return Text(
          'Liquid could not read this template: ${read.error}',
          style: uiStyle(ws.danger),
        );
      }
      final preview = read.data;
      if (preview == null) return const LoadingRow();
      return SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: WsMetrics.space4,
          children: [
            if (preview.about.isNotEmpty)
              Text(preview.about, style: uiStyle(ws.textMuted)),
            if (preview.board.isNotEmpty) TemplateBoard(preview.board),
            TemplateParts(preview),
          ],
        ),
      );
    },
  );
}
