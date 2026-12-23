part of 'fake_workspace.dart';

extension _FakeRoles on FakeWorkspace {
  BridgeApplied? _rolesMutation(BridgeMutation mutation) {
    switch (mutation.kind) {
      case .createAutomation:
        final id = _id();
        final setup = mutation.automationSetup!;
        automations.add(
          BridgeWorkspaceAutomation(
            id: id,
            setup: setup,
            on_: setup.steps.every((step) => step.fill == null),
            owner: setup.trigger?.table,
            role: canEdit,
            missing: missingIn(setup),
          ),
        );
        _automationsChanged();
        return _done(automation: id);
      case .setAutomation:
        _replaceAutomation(
          mutation.automation,
          (kept) => BridgeWorkspaceAutomation(
            id: kept.id,
            setup: mutation.automationSetup!,
            on_: kept.on_,
            last: kept.last,
            owner: mutation.automationSetup!.trigger?.table,
            role: kept.role,
            template: kept.template,
            cameWith: kept.cameWith,
            missing: missingIn(mutation.automationSetup!),
          ),
        );
        return _done();
      case .setAutomationOn:
        _replaceAutomation(
          mutation.automation,
          (kept) => BridgeWorkspaceAutomation(
            id: kept.id,
            setup: kept.setup,
            on_: mutation.on_,
            attention: kept.attention,
            last: kept.last,
            owner: kept.owner,
            role: kept.role,
            template: kept.template,
            cameWith: mutation.on_ ? null : kept.cameWith,
            missing: kept.missing,
          ),
        );
        return _done();
      case .setAutomationRole:
        _replaceAutomation(
          mutation.automation,
          (kept) => BridgeWorkspaceAutomation(
            id: kept.id,
            setup: kept.setup,
            on_: kept.on_,
            attention: kept.attention,
            last: kept.last,
            owner: kept.owner,
            role: mutation.role!,
            template: kept.template,
            cameWith: kept.cameWith,
            missing: kept.missing,
          ),
        );
        return _done();
      case .createRole:
        final id = _id();
        roles.add(BridgeRole(id: id, setup: mutation.roleSetup!));
        _rolesChanged();
        return _done(role: id);
      case .setRole:
        final at = roles.indexWhere((role) => role.id == mutation.role);
        roles[at] = BridgeRole(
          id: roles[at].id,
          setup: mutation.roleSetup!,
          template: roles[at].template,
        );
        _rolesChanged();
        return _done();
      case .removeRole:
        roles.removeWhere((role) => role.id == mutation.role);
        _rolesChanged();
        return _done();
      case .setAgentRole:
        agentRoles = [
          for (final kept in agentRoles)
            if (kept.agent != mutation.agent) kept,
          BridgeAgentRole(agent: mutation.agent!, role: mutation.role!),
        ];
        _rolesChanged();
        return _done();
      case .protectPage:
      case .unprotectPage:
      case .protectSource:
      case .unprotectSource:
        return _done();
      case .bindAppConnection:
        _connect(mutation.block!, mutation.text!, mutation.table);
        return _done();
      case .unbindAppConnection:
        _connect(mutation.block!, mutation.text!, null);
        return _done();
      case .removeAutomation:
        automations.removeWhere((kept) => kept.id == mutation.automation);
        _automationsChanged();
        return _done();
      default:
        return null;
    }
  }

  void _connect(String app, String alias, String? table) {
    final kept = appSummaries[app]!;
    appSummaries[app] = BridgeApp(
      actions: kept.actions,
      draft: null,
      versions: const [],
      connections: [
        for (final connection in kept.connections)
          if (connection.alias == alias)
            BridgeAppConnection(alias: alias, table: table)
          else
            connection,
      ],
    );
  }

  void _rolesChanged() => _changed(const BridgeResource(kind: .roles));

  void _automationsChanged() =>
      _changed(const BridgeResource(kind: .automations));

  void _replaceAutomation(
    String? id,
    BridgeWorkspaceAutomation Function(BridgeWorkspaceAutomation) change,
  ) {
    final at = automations.indexWhere((kept) => kept.id == id);
    if (at < 0) throw 'not found';
    automations[at] = change(automations[at]);
    _automationsChanged();
  }
}
