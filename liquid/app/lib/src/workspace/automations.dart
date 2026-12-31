import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart' show narrowWindow;
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_editor.dart';
import 'lookup.dart';
import 'workspace_state.dart';

const automationsWidth = 1000.0;

const newAutomation = BridgeAutomationSetup(
  name: '',
  conditions: [],
  steps: [],
);

String tableName(WorkspaceState state, String table) =>
    switch (state.tables.value.byId(table)) {
      final known? => titled(known.name),
      null => 'a deleted Table',
    };

String fieldName(BridgeDatabase? database, String? field) =>
    database?.fields.byId(field)?.name ?? 'a removed field';

String whenText(
  WorkspaceState state,
  BridgeTrigger? trigger,
  BridgeDatabase? database,
) => switch (trigger) {
  null => 'Not set yet',
  BridgeTrigger(kind: .dateComes, :final field) =>
    '${fieldName(database, field)} comes',
  BridgeTrigger(kind: .timeComes, :final minute, :final repeat) =>
    '${repeat?.$1.name} at ${formatClock(DateTime(2000, 1, 1, 0, minute ?? 0))}',
  BridgeTrigger(kind: .rowAdded) => 'a row is added',
  BridgeTrigger(kind: .fieldChanged, :final field) =>
    '“${fieldName(database, field)}” changes',
  BridgeTrigger(kind: .clicked, :final field, :final table) =>
    '“${fieldName(database, field)}” in ${tableName(state, table)} is clicked',
};

class const AutomationsDialog({
  super.key,
  required final WorkspaceState state,
  required final VoidCallback onClose,
  final String? first,
}) extends StatefulWidget {
  @override
  State<AutomationsDialog> createState() => _AutomationsDialogState();
}

class _AutomationsDialogState() extends State<AutomationsDialog> {
  late String? _open = widget.first;
  final _databases = <String, BridgeDatabase>{};

  WorkspaceState get _state => widget.state;

  final _root = FocusNode(debugLabel: 'Automations');

  @override
  void initState() {
    super.initState();
    _state.automations.addListener(_readDatabases);
    _state.roles.addListener(_rolesChanged);
    _readDatabases();
    afterBuild(_root.requestFocus);
  }

  @override
  void dispose() {
    _state.automations.removeListener(_readDatabases);
    _state.roles.removeListener(_rolesChanged);
    _root.dispose();
    super.dispose();
  }

  void _rolesChanged() => setState(() {});

  void _readDatabases() {
    for (final automation in _state.automations.value) {
      final table = automation.setup.trigger?.table;
      if (table == null || _databases.containsKey(table)) continue;
      unawaited(_readDatabase(table));
    }
  }

  Future<void> _readDatabase(String table) async {
    try {
      final answer = await _state.read(query(.database, block: table));
      if (!mounted) return;
      if (answer.database case final database?) {
        setState(() => _databases[table] = database);
      }
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  Future<void> _create() async {
    final BridgeApplied created;
    try {
      created = await _state.apply(
        mutation(.createAutomation, automationSetup: newAutomation),
      );
    } on Object {
      return;
    }
    if (mounted) setState(() => _open = created.automation);
  }

  @override
  Widget build(BuildContext context) {
    return LargeDialog(
      onClose: widget.onClose,
      child: Focus(
        focusNode: _root,
        child: FloatingPanel(
          key: const Key('automations'),
          width: automationsWidth,
          constraints: const BoxConstraints(maxHeight: 640),
          child: Material(
            type: .transparency,
            child: switch (_open) {
              final open? => AutomationEditor(
                key: ValueKey(open),
                state: _state,
                automation: open,
                onBack: () => setState(() => _open = null),
                onClose: widget.onClose,
              ),
              null => _list(context),
            },
          ),
        ),
      ),
    );
  }

  Widget _list(BuildContext context) {
    final ws = context.ws;
    final head = smallStyle(ws.textFaint);
    Widget row(List<Widget> cells, {VoidCallback? onTap, Key? key}) =>
        InkButton(
          key: key,
          onTap: onTap,
          child: Container(
            height: WsMetrics.rowTable,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            decoration: ruledBox(ws),
            child: Row(
              children: [
                for (final (index, cell) in cells.indexed)
                  Expanded(flex: const [14, 10, 12, 10, 8][index], child: cell),
              ],
            ),
          ),
        );
    Widget text(String shown, {Color? color}) =>
        OneLine(shown, uiStyle(color ?? ws.text));
    return ValueListenableBuilder(
      valueListenable: _state.automations,
      builder: (context, every, _) {
        final automations = [
          for (final automation in every)
            if (automation.template == null) automation,
        ];
        return Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            DialogHeader(
              title: const Text('Automations'),
              actions: [
                PrimaryButton(
                  label: 'New Automation',
                  onPressed: () => unawaited(_create()),
                ),
              ],
              onClose: widget.onClose,
            ),
            Flexible(
              child: ListView(
                shrinkWrap: true,
                padding: const .fromLTRB(
                  WsMetrics.space7,
                  WsMetrics.space2,
                  WsMetrics.space7,
                  WsMetrics.space6,
                ),
                children: [
                  row([
                    Text('Name', style: head),
                    Text('Belongs to', style: head),
                    Text('When', style: head),
                    Text('Runs as', style: head),
                    Text('Status', style: head),
                  ]),
                  for (final automation in automations)
                    row(
                      key: Key('automation ${automation.id}'),
                      onTap: () => setState(() => _open = automation.id),
                      [
                        text(titled(automation.setup.name)),
                        Row(
                          children: [
                            if (automation.owner != null) ...[
                              Icon(
                                LucideIcons.table,
                                size: 14,
                                color: ws.textFaint,
                              ),
                              const SizedBox(width: WsMetrics.space2),
                            ],
                            Flexible(
                              child: text(switch (automation.owner) {
                                final owner? => tableName(_state, owner),
                                null => 'Workspace',
                              }),
                            ),
                          ],
                        ),
                        text(
                          whenText(
                            _state,
                            automation.setup.trigger,
                            _databases[automation.setup.trigger?.table],
                          ),
                          color: ws.textMuted,
                        ),
                        text(
                          _state.roleName(automation.role),
                          color: ws.textMuted,
                        ),
                        AutomationStatus(automation: automation),
                      ],
                    ),
                  if (automations.isEmpty)
                    Padding(
                      padding: const .all(WsMetrics.space5),
                      child: Text(
                        'No Automations yet. An Automation runs when a row is '
                        'added, a field changes or a button is clicked.',
                        style: TextStyle(color: ws.textFaint),
                      ),
                    ),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class const AutomationStatus({
  super.key,
  required final BridgeWorkspaceAutomation automation,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, label, color) = switch (automation) {
      BridgeWorkspaceAutomation(attention: _?) => (
        LucideIcons.triangleAlert,
        'Needs attention',
        ws.warning,
      ),
      BridgeWorkspaceAutomation(on_: true) => (null, 'On', ws.success),
      _ => (null, 'Off', ws.textFaint),
    };
    return Row(
      children: [
        if (icon == null)
          ColourDot(color)
        else
          Icon(icon, size: 12, color: color),
        const SizedBox(width: WsMetrics.space2),
        Flexible(child: OneLine(label, uiStyle(color))),
      ],
    );
  }
}

class const DialogHeader({
  super.key,
  required final Widget title,
  required final List<Widget> actions,
  required final VoidCallback onClose,
  final VoidCallback? onBack,
  final String backTo = 'All Automations',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final narrow = narrowWindow(context);
    final first = [
      if (onBack case final back?)
        LiquidIconButton(
          icon: LucideIcons.arrowLeft,
          tooltip: backTo,
          onPressed: back,
        ),
      Expanded(
        child: DefaultTextStyle.merge(
          style: TextStyle(
            fontSize: WsMetrics.fsProse,
            fontWeight: WsMetrics.fwSemibold,
            color: ws.text,
          ),
          child: title,
        ),
      ),
      if (!narrow) ...actions,
      LiquidIconButton(
        icon: LucideIcons.x,
        tooltip: 'Close',
        onPressed: onClose,
      ),
    ];
    return Container(
      padding: const .fromLTRB(WsMetrics.space5, 0, WsMetrics.space4, 0),
      decoration: ruledBox(ws),
      child: Column(
        mainAxisSize: .min,
        children: [
          SizedBox(
            height: 56,
            child: Row(spacing: WsMetrics.space3, children: first),
          ),
          if (narrow && actions.isNotEmpty)
            Padding(
              padding: const .only(bottom: WsMetrics.space4),
              child: Row(
                mainAxisAlignment: .end,
                spacing: WsMetrics.space3,
                children: actions,
              ),
            ),
        ],
      ),
    );
  }
}
