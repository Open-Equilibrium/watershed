import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/automation.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'page_icon.dart';
import 'page_views.dart';
import 'workspace_state.dart';
import 'workspace_templates.dart' show TemplatePart;

class const PageLines({
  super.key,
  required final PageViews views,
  required final String area,
}) extends StatefulWidget {
  @override
  State<PageLines> createState() => _PageLinesState();
}

class _PageLinesState() extends State<PageLines> {
  var _shared = const <String>[];
  var _reads = 0;

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;

  late final _changes = Listenable.merge([
    widget.views,
    _state.tables,
    _state.pages(widget.area),
  ]);

  @override
  void initState() {
    super.initState();
    _changes.addListener(_read);
    _read();
  }

  @override
  void dispose() {
    _changes.removeListener(_read);
    super.dispose();
  }

  BridgePage? get _entry => _state.pages(widget.area).value.byId(_page);

  bool get _isTemplate => _entry?.template ?? false;

  Future<void> _read() async {
    if (!_isTemplate) return;
    final read = ++_reads;
    try {
      final shown = await _state.workspace.templatePreview(template: _page);
      if (!mounted || read != _reads) return;
      setState(() => _shared = [...shown.shared.map(titled)]);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  void _use() {
    final entry = _state.templates.own.byId(_page);
    if (entry != null) {
      unawaited(_state.templates.make(widget.area, entry));
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      _state.pages(widget.area),
      _state.tables,
      _state.rowPages,
      _state.automations,
    ]),
    builder: (context, _) {
      final came = [
        for (final automation in _state.automations.value)
          if (automation.cameWith == _page) automation,
      ];
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          if (_state.templates.around(widget.area, _page).lastOrNull
              case final template?)
            template == _page
                ? _template()
                : TemplatePartLine(
                    state: _state,
                    area: widget.area,
                    template: template,
                    open: _page,
                    what: _isTemplate ? 'template' : 'Page',
                  ),
          if (came.isNotEmpty) _came(came),
        ],
      );
    },
  );

  Widget _template() => _PageLine(
    key: const Key('template line'),
    icon: LucideIcons.layoutGrid,
    text: _shared.isEmpty
        ? 'This is a template. What you change here is in every new Page made '
              'from it.'
        : 'This is a template. Pages made from it use the same '
              '${_shared.length == 1 ? 'Table' : 'Tables'}: '
              '${_shared.join(', ')}.',
    actions: [
      _Parts(state: _state, area: widget.area, template: _page, open: _page),
      SecondaryButton(
        key: const Key('use template'),
        label: 'New Page from template',
        onPressed: _use,
      ),
    ],
  );

  Widget _came(List<BridgeWorkspaceAutomation> came) => _PageLine(
    key: const Key('automations line'),
    icon: LucideIcons.zap,
    text: came.length == 1
        ? '“${titled(came.single.setup.name)}” came along switched off.'
        : '${came.length} Automations came along switched off.',
    actions: [
      GhostButton(
        key: const Key('leave automations off'),
        label: 'Not now',
        onPressed: () => unawaited(_state.templates.leaveAutomationsOff(_page)),
      ),
      SecondaryButton(
        key: const Key('set up automations'),
        label: came.length == 1 ? 'Set up…' : 'Show them…',
        onPressed: () => _state.showAutomation?.call(
          came.length == 1 ? came.single.id : null,
        ),
      ),
    ],
  );
}

class const TemplatePartLine({
  super.key,
  required final WorkspaceState state,
  required final String area,
  required final String template,
  required final String open,
  required final String what,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _PageLine(
    key: const Key('template line'),
    icon: LucideIcons.layoutGrid,
    text:
        'This $what belongs to ${what == 'template' ? '' : 'the template '}'
        '“${titled(state.titleOf(template))}” and comes along with it.',
    actions: [_Parts(state: state, area: area, template: template, open: open)],
  );
}

class const _Parts({
  required final WorkspaceState state,
  required final String area,
  required final String template,
  required final String open,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final parts = state.templates.parts(area, template).toList();
    if (parts.length < 2) return const SizedBox.shrink();
    return MenuButton<TemplatePart>(
      key: const Key('template parts'),
      trigger: (toggle) => GhostButton(
        label: 'Pages and Tables',
        icon: LucideIcons.chevronDown,
        onPressed: toggle!,
      ),
      entries: (choose) => [
        for (final part in parts)
          MenuRow(
            leading: Padding(
              padding: EdgeInsetsDirectional.only(
                start: part.depth * WsMetrics.space4,
              ),
              child: PageIcon(
                part.icon,
                fallback: part.table ? LucideIcons.table : LucideIcons.file,
              ),
            ),
            label: titled(part.title),
            checked: part.id == open,
            onTap: () => choose(part),
          ),
      ],
      onSelected: (part) => part.table
          ? state.openTable(part.id)
          : state.open.value = OpenPage(area, part.id),
    );
  }
}

class const _PageLine({
  super.key,
  required final IconData icon,
  required final String text,
  required final List<Widget> actions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const .only(bottom: WsMetrics.space3),
      padding: const .symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space2,
      ),
      decoration: roundedBox(ws.subtle),
      child: Wrap(
        alignment: .spaceBetween,
        crossAxisAlignment: .center,
        spacing: WsMetrics.space4,
        runSpacing: WsMetrics.space2,
        children: [
          Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space3,
            children: [
              Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
              Flexible(child: Text(text, style: compactStyle(ws.textMuted))),
            ],
          ),
          FocusableButtons(
            child: Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space2,
              children: actions,
            ),
          ),
        ],
      ),
    );
  }
}
