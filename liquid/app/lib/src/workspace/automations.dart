import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart' show narrowWindow;
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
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
