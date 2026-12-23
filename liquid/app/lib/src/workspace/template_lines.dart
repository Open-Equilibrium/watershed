import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/automation.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'page_views.dart';
import 'template_dialog.dart';
import 'workspace_state.dart';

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

  String? get _around {
    final parent = _entry?.parent;
    return parent == null ? null : _state.titleOf(parent);
  }

  Future<void> _read() async {
    if (!_isTemplate) return;
    final read = ++_reads;
    try {
      final choices = await _state.workspace.templateChoices(page: _page);
      if (!mounted || read != _reads) return;
      setState(
        () => _shared = [
          for (final part in choices.parts)
            if (part.under == null) titled(part.name),
        ],
      );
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
    listenable: .merge([_state.pages(widget.area), _state.automations]),
    builder: (context, _) {
      final came = [
        for (final automation in _state.automations.value)
          if (automation.cameWith == _page) automation,
      ];
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          if (_isTemplate) _template(context),
          if (came.isNotEmpty) _came(came),
        ],
      );
    },
  );

  Widget _template(BuildContext context) => _PageLine(
    key: const Key('template line'),
    icon: LucideIcons.layoutGrid,
    text: _around != null
        ? 'This template belongs to “${titled(_around!)}” and comes along '
              'with it.'
        : _shared.isEmpty
        ? 'This is a template. What you change here is in every new Page made '
              'from it.'
        : 'This is a template. Pages made from it show the same '
              '${_shared.length == 1 ? 'Table' : 'Tables'}: '
              '${_shared.join(', ')}.',
    actions: [
      if (_around == null && _shared.isNotEmpty)
        SecondaryButton(
          key: const Key('change template'),
          label: 'Change…',
          onPressed: () =>
              unawaited(changeTemplateTables(context, _state, _page)),
        ),
      if (_around == null)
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
          Row(mainAxisSize: .min, spacing: WsMetrics.space2, children: actions),
        ],
      ),
    );
  }
}
