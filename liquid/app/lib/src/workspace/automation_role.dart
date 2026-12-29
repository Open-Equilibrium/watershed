import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/automation.dart';
import '../rust/api/role.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_tokens.dart';
import 'lookup.dart';
import 'roles.dart' show allowed;
import 'workspace_state.dart';

class AutomationRole(final WorkspaceState _state) extends ChangeNotifier {
  this {
    _state.roles.addListener(_read);
    _state.tables.addListener(_read);
  }

  final _allows = <String, Map<String, BridgeAllows>>{};
  BridgeWorkspaceAutomation? _automation;
  var _reads = 0;
  var _disposed = false;

  void follow(BridgeWorkspaceAutomation? automation) {
    if (automation == _automation) return;
    _automation = automation;
    _read();
  }

  List<(String, String)> get _needs {
    final setup = _automation?.setup;
    final table = setup?.trigger?.table;
    if (setup == null || table == null) return const [];
    return [
      ('Read', table),
      for (final step in setup.steps) ...[
        if (step.table case final read? when step.kind == .changeRows)
          ('Read', read),
        if (switch (step.kind) {
              .set_ || .change || .fill || .assign => table,
              .addRow || .changeRows => step.table,
              .createPage => step.row ? table : null,
              .notify => null,
            }
            case final changed?)
          ('Apply', changed),
      ],
    ];
  }

  bool get known => _needs.isNotEmpty && _allows.isNotEmpty;

  ({String capability, String table})? get lacks {
    for (final (capability, table) in _needs) {
      final allows = _allows[table]?[_automation!.role];
      if (allows != null && !allowed(allows, capability)) {
        return (
          capability: capability,
          table: _state.tables.value.byId(table)?.name ?? 'a deleted Table',
        );
      }
    }
    return null;
  }

  void _read() {
    final read = ++_reads;
    unawaited(() async {
      final found = <String, Map<String, BridgeAllows>>{};
      try {
        for (final table in {for (final (_, table) in _needs) table}) {
          found[table] = await _state.allowsOn(table);
        }
      } on Object {
        return;
      }
      if (_disposed || read != _reads) return;
      _allows
        ..clear()
        ..addAll(found);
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
      (:final capability, :final table) => 'allows no $capability on $table',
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
