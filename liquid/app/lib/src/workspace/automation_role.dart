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
    _state.roles.addListener(_read);
    _state.tables.addListener(_read);
  }

  BridgeWorkspaceAutomation? _automation;
  BridgeRoleLack? _lacks;
  var _known = false;
  var _reads = 0;
  var _disposed = false;

  bool get known => _known;

  BridgeRoleLack? get lacks => _lacks;

  void follow(BridgeWorkspaceAutomation? automation) {
    if (automation == _automation) return;
    _automation = automation;
    _read();
  }

  void _read() {
    final automation = _automation;
    if (automation == null) return;
    final read = ++_reads;
    unawaited(() async {
      BridgeRoleLack? lacks;
      var known = automation.setup.trigger != null;
      try {
        lacks = await _state.workspace.roleLacks(automation: automation.id);
      } on Object {
        known = false;
      }
      if (_disposed || read != _reads) return;
      _lacks = lacks;
      _known = known;
      notifyListeners();
    }());
  }

  @override
  void dispose() {
    _disposed = true;
    _state.roles.removeListener(_read);
    _state.tables.removeListener(_read);
    super.dispose();
  }
}

extension RoleLackText on BridgeRoleLack {
  String get does => switch (capability) {
    'Read' => 'read',
    _ when area => 'add Pages to',
    _ => 'change rows in',
  };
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
      final lack? => 'allows no ${lack.capability} on ${lack.name}',
      null => null,
    };
    return Row(
      spacing: WsMetrics.space3,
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
              Text(
                missing ?? 'allows every step',
                style: TextStyle(
                  color: missing == null ? ws.success : ws.danger,
                ),
              ),
            ],
          ),
      ],
    );
  }
}
