import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/automation.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_tokens.dart';
import 'workspace_state.dart';

class AutomationRole(final WorkspaceState _state) extends ChangeNotifier {
  this {
    _changes.addListener(_read);
  }

  late final _changes = Listenable.merge([
    _state.roles,
    _state.tables,
    _state.templates.changed,
  ]);
  BridgeWorkspaceAutomation? _automation;
  var _reads = 0;
  bool known = false;
  (String, String)? lacks;

  void follow(BridgeWorkspaceAutomation? automation) {
    if (automation == _automation) return;
    _automation = automation;
    unawaited(_read());
  }

  Future<void> _read() async {
    final read = ++_reads;
    final automation = _automation;
    known = false;
    lacks = null;
    notifyListeners();
    if (automation == null || automation.setup.trigger == null) return;
    try {
      final denial = await _state.workspace.automationDenial(
        automation: automation.id,
      );
      if (read != _reads) return;
      known = true;
      lacks = denial;
      notifyListeners();
    } on Object {
      return;
    }
  }

  @override
  void dispose() {
    _reads++;
    _changes.removeListener(_read);
    super.dispose();
  }
}

class const RunsAs({
  super.key,
  required final WorkspaceState state,
  required final BridgeWorkspaceAutomation automation,
  required final AutomationRole role,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final missing = switch (role.lacks) {
      (final capability, final scope) => 'allows no $capability on $scope',
      null => null,
    };
    return Wrap(
      spacing: WsMetrics.space3,
      crossAxisAlignment: .center,
      children: [
        Token(
          name: 'runs as',
          label: state.roleName(automation.role),
          choices: [
            for (final listed in state.roles.value)
              (
                listed.setup.name,
                listed.id == automation.role,
                () => state
                    .apply(
                      mutation(
                        .setAutomationRole,
                        automation: automation.id,
                        role: listed.id,
                      ),
                    )
                    .ignore(),
              ),
          ],
        ),
        if (role.known)
          Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space1,
            children: [
              Icon(
                missing == null ? LucideIcons.check : LucideIcons.x,
                size: 14,
                color: missing == null ? ws.success : ws.danger,
              ),
              Flexible(
                child: Text(
                  missing ?? 'allows every step',
                  style: TextStyle(
                    color: missing == null ? ws.success : ws.danger,
                  ),
                ),
              ),
            ],
          ),
      ],
    );
  }
}
