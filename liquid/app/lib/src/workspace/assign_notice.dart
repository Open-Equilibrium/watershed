import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/automation.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'lookup.dart' show titled;
import 'workspace_state.dart';

class AssignNotice extends StatelessWidget {
  const AssignNotice({super.key, required this.state, required this.table});

  final WorkspaceState state;
  final String table;

  bool _waits(BridgeWorkspaceAutomation automation) =>
      !automation.on_ &&
      automation.last == null &&
      automation.attention == null &&
      automation.setup.trigger?.table == table &&
      assignsRows(automation.setup);

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.automations,
    builder: (context, automations, _) {
      final show = state.showAutomation;
      final waiting = automations.where(_waits).firstOrNull;
      if (waiting == null || show == null) return const SizedBox.shrink();
      return Padding(
        padding: const EdgeInsets.only(bottom: WsMetrics.space3),
        child: WarningNotice(
          '“${titled(waiting.setup.name)}” is off. Choose the project and the '
          'permissions its threads start with.',
          info: true,
          actions: [
            SecondaryButton(
              label: 'Set up…',
              onPressed: () => show(waiting.id),
            ),
          ],
        ),
      );
    },
  );
}
