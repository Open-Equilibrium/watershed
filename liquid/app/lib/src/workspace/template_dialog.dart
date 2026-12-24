import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/templates.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import 'lookup.dart';
import 'page_icon.dart';
import 'table_cells.dart' show CellCheckbox;
import 'workspace_state.dart';

Future<void> saveAsTemplate(
  BuildContext context,
  WorkspaceState state,
  String page,
) async {
  final copied = await _ask(context, state, page, change: false);
  if (copied != null) await state.templates.save(page, copied);
}

Future<void> changeTemplateTables(
  BuildContext context,
  WorkspaceState state,
  String page,
) async {
  final copied = await _ask(context, state, page, change: true);
  if (copied != null) await state.templates.change(page, copied);
}

Future<BridgeCopied?> _ask(
  BuildContext context,
  WorkspaceState state,
  String page, {
  required bool change,
}) => showDialog<BridgeCopied>(
  context: context,
  barrierColor: Colors.transparent,
  builder: (_) => _TemplateQuestion(state, page, change: change),
);

class const _TemplateQuestion(
  final WorkspaceState state,
  final String page, {
  required final bool change,
}) extends StatefulWidget {
  @override
  State<_TemplateQuestion> createState() => _TemplateQuestionState();
}

class _TemplateQuestionState() extends State<_TemplateQuestion> {
  BridgeTemplateChoices? _choices;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final state = widget.state;
    await state.settled;
    try {
      final read = await state.workspace.templateChoices(page: widget.page);
      if (!mounted) return;
      if (widget.change || read.parts.isNotEmpty) {
        setState(() => _choices = read);
      } else {
        _close(BridgeCopied(pages: read.pages.isNotEmpty, parts: const []));
      }
    } on Object catch (error) {
      state.report('Liquid could not read what this Page shows: $error');
      if (mounted) _close();
    }
  }

  void _close([BridgeCopied? copied]) => Navigator.of(context).pop(copied);

  @override
  Widget build(BuildContext context) => switch (_choices) {
    null => const SizedBox.shrink(),
    final choices => LargeDialog(
      onClose: _close,
      child: TemplateDialog(
        state: widget.state,
        page: widget.page,
        title: titled(widget.state.titleOf(widget.page)),
        choices: choices,
        change: widget.change,
      ),
    ),
  };
}

class const TemplateDialog({
  super.key,
  required final WorkspaceState state,
  required final String page,
  required final String title,
  required final BridgeTemplateChoices choices,
  required final bool change,
}) extends StatefulWidget {
  @override
  State<TemplateDialog> createState() => _TemplateDialogState();
}

class _TemplateDialogState() extends State<TemplateDialog> {
  late final _own = {
    for (final part in widget.choices.parts)
      if (part.own) part.id,
  };
  final _rows = <String>{};
  late var _pages = widget.choices.pages.isNotEmpty && !widget.change;
  var _along = const BridgeTemplateAlong(automations: [], templates: []);
  var _asked = 0;

  BridgeCopied get _copied => BridgeCopied(
    pages: _pages,
    parts: [
      for (final part in widget.choices.parts)
        if (_own.contains(part.id))
          BridgeCopiedPart(
            id: part.id,
            app: part.app,
            rows: _rows.contains(part.id),
          ),
    ],
  );

  @override
  void initState() {
    super.initState();
    unawaited(_readAutomations());
  }

  Future<void> _readAutomations() async {
    final asked = ++_asked;
    try {
      final read = await widget.state.workspace.templateAlong(
        page: widget.page,
        copied: _copied,
      );
      if (mounted && asked == _asked) setState(() => _along = read);
    } on Object catch (error) {
      widget.state.readFailed(error);
    }
  }

  void _set(VoidCallback change) {
    setState(change);
    unawaited(_readAutomations());
  }

  void _close([BridgeCopied? copied]) => Navigator.of(context).pop(copied);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final BridgeTemplateChoices(:pages, :parts) = widget.choices;
    return CallbackShortcuts(
      bindings: {escapeKey: _close},
      child: Focus(
        autofocus: true,
        child: Dialog(
          key: const Key('template dialog'),
          backgroundColor: Colors.transparent,
          elevation: 0,
          child: FloatingPanel(
            constraints: const BoxConstraints(maxWidth: 800),
            child: Material(
              type: .transparency,
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                children: [
                  DialogHeader(
                    title: Text(
                      widget.change
                          ? 'Change the template “${widget.title}”'
                          : 'Save “${widget.title}” as a template',
                      maxLines: 1,
                      overflow: .ellipsis,
                    ),
                    actions: const [],
                    onClose: _close,
                  ),
                  Flexible(
                    child: SingleChildScrollView(
                      padding: const .all(WsMetrics.space6),
                      child: Column(
                        crossAxisAlignment: .stretch,
                        spacing: WsMetrics.space4,
                        children: [
                          Text(
                            'Each Page made from it gets its own copy of a '
                            'Table, or shows the same one.',
                            style: uiStyle(ws.textMuted),
                          ),
                          DecoratedBox(
                            decoration: BoxDecoration(
                              border: Border(top: BorderSide(color: ws.border)),
                            ),
                            child: Column(
                              children: [for (final part in parts) _part(part)],
                            ),
                          ),
                          if (pages.isNotEmpty && !widget.change)
                            _Tick(
                              key: const Key('copy pages'),
                              on: _pages,
                              label:
                                  'Its ${plural(pages.length, 'Page')} inside',
                              detail: pages.map(titled).join(', '),
                              onTap: () => _set(() => _pages = !_pages),
                            ),
                          if (_along.automations.isNotEmpty ||
                              _along.templates.isNotEmpty ||
                              parts.any((part) => part.app))
                            _brought(ws),
                        ],
                      ),
                    ),
                  ),
                  Padding(
                    padding: const .fromLTRB(
                      WsMetrics.space6,
                      0,
                      WsMetrics.space6,
                      WsMetrics.space6,
                    ),
                    child: Row(
                      mainAxisAlignment: .end,
                      spacing: WsMetrics.space3,
                      children: [
                        SecondaryButton(label: 'Cancel', onPressed: _close),
                        PrimaryButton(
                          key: const Key('keep template'),
                          label: widget.change
                              ? 'Change template'
                              : 'Save as template',
                          onPressed: () => _close(_copied),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  String _why(BridgeTemplateChoice part) {
    final under = widget.choices.parts
        .where((known) => known.id == part.under)
        .firstOrNull;
    return switch (part) {
      BridgeTemplateChoice(always: true) =>
        'It belongs to the template this Page is in',
      BridgeTemplateChoice(:final elsewhere) when elsewhere > 0 =>
        elsewhere == 1
            ? '1 other Page shows it'
            : '$elsewhere other Pages show it',
      _ when under == null => 'Only this Page shows it',
      BridgeTemplateChoice(own: false) when under.own =>
        '${titled(under.name)} and other Tables use it',
      _ => '${titled(under.name)} use it',
    };
  }

  Widget _part(BridgeTemplateChoice part) {
    final ws = context.ws;
    final own = _own.contains(part.id);
    return Container(
      key: ValueKey('part ${part.id}'),
      constraints: const BoxConstraints(minHeight: 52),
      padding: const .symmetric(vertical: WsMetrics.space2),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space4,
        children: [
          Expanded(
            child: Padding(
              padding: EdgeInsetsDirectional.only(
                start: part.under == null ? 0 : WsMetrics.space7,
              ),
              child: Row(
                spacing: WsMetrics.space3,
                children: [
                  PageIcon(
                    part.icon,
                    fallback: part.app
                        ? LucideIcons.appWindow
                        : LucideIcons.table,
                    size: WsMetrics.iconMd,
                  ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: .start,
                      children: [
                        Text(
                          titled(part.name),
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: uiStyle(ws.text, WsMetrics.fwMedium),
                        ),
                        Text(_why(part), style: smallStyle(ws.textMuted)),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (part.always)
            Text('Its own copy', style: compactStyle(ws.text))
          else
            Segments<bool>(
              options: [
                (true, 'Its own copy'),
                (false, part.app ? 'The same App' : 'The same Table'),
              ],
              selected: own,
              onSelect: (own) =>
                  _set(() => own ? _own.add(part.id) : _own.remove(part.id)),
            ),
          SizedBox(
            width: 176,
            child: switch ((own, part.rows)) {
              (false, _) => Text(
                'Nothing is copied',
                textAlign: .end,
                style: compactStyle(ws.textFaint),
              ),
              (true, 0) => null,
              (true, final rows) => Align(
                alignment: .centerEnd,
                child: _Tick(
                  key: ValueKey('rows ${part.id}'),
                  on: _rows.contains(part.id),
                  label: rows == 1 ? 'With its 1 row' : 'With its $rows rows',
                  onTap: () =>
                      _set(() => _rows.remove(part.id) || _rows.add(part.id)),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }

  Widget _brought(WsPalette ws) {
    final BridgeTemplateAlong(:automations, templates: brings) = _along;
    final coming = [
      for (final known in automations)
        if (known.staysFor == null) titled(known.name),
    ];
    final staying = [
      for (final known in automations)
        if (known.staysFor != null) known,
    ];
    TextSpan strong(String text) =>
        TextSpan(text: text, style: uiStyle(ws.text, WsMetrics.fwSemibold));
    TextSpan plain(String text) =>
        TextSpan(text: text, style: uiStyle(ws.text));
    TextSpan muted(String text) =>
        TextSpan(text: text, style: uiStyle(ws.textMuted));
    return Container(
      key: const Key('brought automations'),
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          if (coming.isNotEmpty)
            Text.rich(
              TextSpan(
                children: [
                  strong(
                    '${plural(coming.length, 'Automation')} '
                    '${coming.length == 1 ? 'comes' : 'come'} along, '
                    'switched off: ',
                  ),
                  plain(coming.join(', ')),
                ],
              ),
            ),
          if (brings.isNotEmpty)
            Text.rich(
              TextSpan(
                children: [
                  strong(
                    '${plural(brings.length, 'template')} '
                    '${brings.length == 1 ? 'comes' : 'come'} along: ',
                  ),
                  plain('${brings.map(titled).join(', ')}. '),
                  muted('The Pages made from it show the copied Tables.'),
                ],
              ),
            ),
          if (staying.isNotEmpty)
            Text.rich(
              TextSpan(
                children: [
                  strong(
                    '${staying.length} ${staying.length == 1 ? 'stays' : 'stay'} here: ',
                  ),
                  for (final known in staying) ...[
                    plain('${titled(known.name)}. '),
                    muted(
                      known.forRows
                          ? 'It names rows of ${titled(known.staysFor)}, '
                                'which are not copied. '
                          : 'It uses ${titled(known.staysFor)}, '
                                'which is not copied. ',
                    ),
                  ],
                ],
              ),
            ),
          Text.rich(
            muted(
              'Agents, projects, access and connections are asked for again '
              'in each new Page.',
            ),
          ),
        ],
      ),
    );
  }
}

class const _Tick({
  super.key,
  required final bool on,
  required final String label,
  required final VoidCallback onTap,
  final String? detail,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MergeSemantics(
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onTap: onTap,
        child: Padding(
          padding: const .symmetric(
            horizontal: WsMetrics.space1,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space3,
            children: [
              CellCheckbox(checked: on),
              Flexible(
                child: Text.rich(
                  TextSpan(
                    text: label,
                    children: [
                      if (detail case final detail?)
                        TextSpan(
                          text: '  $detail',
                          style: TextStyle(color: ws.textMuted),
                        ),
                    ],
                  ),
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: compactStyle(ws.text),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
