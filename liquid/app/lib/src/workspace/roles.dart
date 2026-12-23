import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/session_card_rows.dart' show CardChoice;
import '../controls.dart';
import '../text.dart';
import '../rust/api/automation.dart';
import '../rust/api/role.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automation_tokens.dart' show Token;
import 'explorer.dart' show untitled;
import 'lookup.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'workspace_state.dart';

part 'role_grants.dart';

const capabilities = ['Read', 'Propose', 'Apply', 'Approve', 'Manage'];

const otherAgents = 'other-agents';

const sensitiveNames = {
  BridgeSensitive.deletion: 'Deleting and losing values',
  BridgeSensitive.permission: 'Permissions',
  BridgeSensitive.grant: 'Grants',
  BridgeSensitive.automation: 'Automations',
};

bool pageProtected(WorkspaceState state, String page) =>
    state.areas.value
        .expand((area) => state.pages(area.id).value)
        .where((known) => known.id == page)
        .firstOrNull
        ?.protected ??
    false;

bool sourceProtected(WorkspaceState state, String source) =>
    state.areas.value
        .expand((area) => state.sources(area.id).value)
        .where((known) => known.id == source)
        .firstOrNull
        ?.protected ??
    false;

Future<void> setProtection(
  WorkspaceState state, {
  String? page,
  String? source,
  required bool on,
}) {
  final kind = page != null ? BridgeTargetKind.page : BridgeTargetKind.source;
  final id = page ?? source!;
  final roles = [
    for (final role in state.roles.value)
      if (role.setup.grants.any(
        (grant) => grant.kind == kind && grant.id == id,
      ))
        role.id,
  ];
  final change = switch ((page, on)) {
    (final page?, true) => mutation(.protectPage, page: page, roles: roles),
    (final page?, false) => mutation(.unprotectPage, page: page),
    (_, true) => mutation(.protectSource, source: id, roles: roles),
    _ => mutation(.unprotectSource, source: id),
  };
  return state.apply(change).then<void>((_) {}, onError: (Object _) {});
}

String agentRoleOf(WorkspaceState state, String agent) =>
    state.agentRoles.value
        .where((known) => known.agent == agent)
        .firstOrNull
        ?.role ??
    canEditRole(state);

bool allowed(BridgeAllows allows, String capability) => switch (capability) {
  'Read' => allows.read,
  'Propose' => allows.propose,
  'Apply' => allows.apply,
  'Approve' => allows.approve,
  _ => allows.manage,
};

BridgeAllows allowing(BridgeAllows allows, String capability, bool on) =>
    BridgeAllows(
      read: capability == 'Read' ? on : allows.read,
      propose: capability == 'Propose' ? on : allows.propose,
      apply: capability == 'Apply' ? on : allows.apply,
      approve: capability == 'Approve' ? on : allows.approve,
      manage: capability == 'Manage' ? on : allows.manage,
    );

String allowsText(BridgeAllows allows) {
  final listed = [
    for (final capability in capabilities)
      if (allowed(allows, capability)) capability,
  ];
  return listed.isEmpty ? 'nothing' : listed.join(', ');
}

const _read = BridgeAllows(
  read: true,
  propose: false,
  apply: false,
  approve: false,
  manage: false,
);

class const RolesPane({super.key, required final WorkspaceState state})
    extends StatefulWidget {
  @override
  State<RolesPane> createState() => _RolesPaneState();
}

class _RolesPaneState() extends State<RolesPane> {
  String? _chosen;
  final _name = TextEditingController();
  String? _named;
  bool _editing = false;
  int _writes = 0;
  ({String role, BridgeRoleSetup setup, List<BridgeRole> base})? _unsaved;

  WorkspaceState get _state => widget.state;

  BridgeRole? get _role {
    final roles = _state.roles.value;
    return roles.where((role) => role.id == _chosen).firstOrNull ??
        roles.firstOrNull;
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  BridgeRoleSetup _latest(BridgeRole role) {
    final unsaved = _unsaved;
    return unsaved != null && unsaved.role == role.id
        ? unsaved.setup
        : role.setup;
  }

  void _write(BridgeRole role, BridgeRoleSetup setup) {
    _unsaved = (role: role.id, setup: setup, base: _state.roles.value);
    _writes++;
    if (mounted) setState(() {});
    unawaited(
      _state
          .apply(mutation(.setRole, role: role.id, roleSetup: setup))
          .then<void>(
            (_) => _writes--,
            onError: (Object _) {
              _writes--;
              if (mounted) {
                setState(() {
                  if (identical(_unsaved?.setup, setup)) _unsaved = null;
                });
              }
            },
          ),
    );
  }

  void _rename(BridgeRole role, String name) {
    final latest = _latest(role);
    if (name == latest.name) return;
    _write(
      role,
      BridgeRoleSetup(
        name: name,
        grants: latest.grants,
        sensitive: latest.sensitive,
      ),
    );
  }

  Future<void> _create() async {
    try {
      final created = await _state.apply(
        mutation(
          .createRole,
          roleSetup: const BridgeRoleSetup(
            name: 'New Role',
            grants: [],
            sensitive: BridgeSensitive.values,
          ),
        ),
      );
      if (mounted) setState(() => _chosen = created.role);
    } on Object {
      return;
    }
  }

  void _assign(BridgeWorkspaceAutomation automation, String role) => _state
      .apply(
        mutation(.setAutomationRole, automation: automation.id, role: role),
      )
      .ignore();

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      _state.roles,
      _state.agentRoles,
      _state.automations,
      _state.tables,
      _state.areas,
      _state.apps,
    ]),
    builder: (context, _) => _build(context),
  );

  Widget _build(BuildContext context) {
    final ws = context.ws;
    final role = _role;
    final unsaved = _unsaved;
    if (unsaved != null &&
        _writes == 0 &&
        !identical(_state.roles.value, unsaved.base)) {
      _unsaved = null;
    }
    if (role != null) {
      final name = _latest(role).name;
      if (_named != role.id || (!_editing && _name.text != name)) {
        _named = role.id;
        writeText(_name, TextEditingValue(text: name));
      }
    }
    final automations = _state.automations.value;
    return Material(
      type: .transparency,
      child: ListView(
        padding: const .all(WsMetrics.space7),
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  'Roles',
                  style: TextStyle(
                    fontSize: WsMetrics.fsH3,
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
              ),
              SecondaryButton(
                label: 'New Role',
                icon: LucideIcons.plus,
                onPressed: () => unawaited(_create()),
              ),
            ],
          ),
          const SizedBox(height: WsMetrics.space5),
          Row(
            crossAxisAlignment: .start,
            children: [
              SizedBox(
                width: 200,
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    for (final listed in _state.roles.value)
                      _RoleRow(
                        role: listed,
                        chosen: listed.id == role?.id,
                        assigned: automations
                            .where((kept) => kept.role == listed.id)
                            .length,
                        onTap: () => setState(() => _chosen = listed.id),
                      ),
                    const SizedBox(height: WsMetrics.space5),
                    Text('Agents', style: smallStyle(ws.textFaint)),
                    const SizedBox(height: WsMetrics.space2),
                    _AgentRow(
                      state: _state,
                      agent: _state.builtInAgent,
                      name: 'Tide',
                    ),
                    const SizedBox(height: WsMetrics.space2),
                    _AgentRow(
                      state: _state,
                      agent: otherAgents,
                      name: 'Other agents',
                    ),
                  ],
                ),
              ),
              const SizedBox(width: WsMetrics.space6),
              if (role != null)
                Expanded(child: _editor(context, role, automations)),
            ],
          ),
        ],
      ),
    );
  }

  Widget _editor(
    BuildContext context,
    BridgeRole role,
    List<BridgeWorkspaceAutomation> automations,
  ) {
    final ws = context.ws;
    final fixed = role.template == .canManage;
    final latest = _latest(role);
    final grants = latest.grants;
    final targets = fixed && grants.every((g) => g.kind == .workspace)
        ? const <_Target>[]
        : _targets(_state);
    String title(BridgeWorkspaceAutomation automation) =>
        titled(automation.setup.name);
    void setGrants(List<BridgeGrant> grants) => _write(
      role,
      BridgeRoleSetup(
        name: latest.name,
        grants: grants,
        sensitive: latest.sensitive,
      ),
    );
    void setSensitive(BridgeSensitive kind, bool on) => _write(
      role,
      BridgeRoleSetup(
        name: latest.name,
        grants: grants,
        sensitive: [
          for (final each in BridgeSensitive.values)
            if (each == kind ? on : latest.sensitive.contains(each)) each,
        ],
      ),
    );
    final muted = TextStyle(color: ws.textMuted);
    Widget label(String text) =>
        SizedBox(width: 110, child: Text(text, style: muted));
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space4,
      children: [
        Row(
          children: [
            label('Name'),
            Expanded(
              child: Focus(
                onFocusChange: (focused) {
                  _editing = focused;
                  if (!focused) _rename(role, _name.text);
                },
                child: TextField(
                  key: const Key('role name'),
                  controller: _name,
                  enabled: !fixed,
                  onSubmitted: (name) => _rename(role, name),
                  decoration: .collapsed(
                    hintText: untitled,
                    hintStyle: TextStyle(color: ws.textFaint),
                  ),
                ),
              ),
            ),
            if (role.template == null)
              MoreMenu(
                key: const Key('role actions'),
                items: [
                  (
                    LucideIcons.trash,
                    'Delete Role',
                    () => _state
                        .apply(mutation(.removeRole, role: role.id))
                        .ignore(),
                  ),
                ],
              ),
          ],
        ),
        Row(
          crossAxisAlignment: .start,
          children: [
            label('Assigned to'),
            Expanded(
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: .center,
                children: [
                  for (final automation in automations)
                    if (automation.role == role.id)
                      Chip(
                        avatar: Icon(
                          LucideIcons.zap,
                          size: 14,
                          color: ws.accent,
                        ),
                        label: Text(title(automation)),
                        deleteIcon: Icon(
                          LucideIcons.x,
                          size: 14,
                          color: ws.textMuted,
                        ),
                        deleteButtonTooltipMessage: 'Run as Can edit',
                        onDeleted: role.template == .canEdit
                            ? null
                            : () => _assign(automation, canEditRole(_state)),
                      ),
                  Token(
                    name: 'assign',
                    label: 'Assign…',
                    add: true,
                    choices: [
                      for (final automation in automations)
                        if (automation.role != role.id)
                          (
                            title(automation),
                            false,
                            () => _assign(automation, role.id),
                          ),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
        _Grid(
          state: _state,
          targets: {
            for (final target in targets.reversed)
              (target.kind, target.id): target,
          },
          grants: grants,
          fixed: fixed,
          onChanged: setGrants,
        ),
        if (!fixed) _addGrant(targets, grants, setGrants),
        Row(
          crossAxisAlignment: .start,
          children: [
            label('Sensitive changes'),
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Wrap(
                    spacing: WsMetrics.space4,
                    runSpacing: WsMetrics.space2,
                    children: [
                      for (final kind in BridgeSensitive.values)
                        Row(
                          mainAxisSize: .min,
                          children: [
                            Checkbox(
                              key: Key('sensitive ${kind.name}'),
                              value: latest.sensitive.contains(kind),
                              onChanged: fixed
                                  ? null
                                  : (on) => setSensitive(kind, on ?? false),
                            ),
                            Text(sensitiveNames[kind]!),
                          ],
                        ),
                    ],
                  ),
                  Text(
                    'An agent’s sensitive change waits for your approval.',
                    style: smallStyle(ws.textMuted),
                  ),
                ],
              ),
            ),
          ],
        ),
        Text(
          fixed
              ? 'Can manage holds every capability, and the person who made '
                    'this Workspace always holds it.'
              : 'Anything not listed is denied. Propose and Approve matter '
                    'once agents act; Manage covers rights, protection and '
                    'deletion of what it lists.',
          style: smallStyle(ws.textFaint),
        ),
      ],
    );
  }
}

String canEditRole(WorkspaceState state) =>
    state.roles.value.firstWhere((role) => role.template == .canEdit).id;

int? _level(BridgeRole role) => switch (role.setup.grants) {
  [BridgeGrant(kind: .workspace, :final allows)] =>
    allows.manage
        ? 3
        : allows.apply
        ? 2
        : allows.propose
        ? 1
        : 0,
  _ => null,
};

int? _levelOf(WorkspaceState state, String id) {
  final role = state.roles.value.where((role) => role.id == id).firstOrNull;
  return role == null ? null : _level(role);
}

String? roleSays(WorkspaceState state, String role) =>
    switch (_levelOf(state, role)) {
      3 => 'Also permissions and Roles.',
      2 => 'Changes apply at once. You see them in Changes to review.',
      1 => 'Every change to text and Tables waits for your Allow.',
      0 => 'Reads, changes nothing.',
      _ => null,
    };

class const _AgentRow({
  required final WorkspaceState state,
  required final String agent,
  required final String name,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.agentRoles, state.roles]),
    builder: (context, _) {
      final current = agentRoleOf(state, agent);
      return CardChoice<String>(
        key: const Key('token agent role'),
        label: name,
        value: state.roleName(current),
        options: [
          for (final listed in state.roles.value)
            (listed.id, listed.setup.name),
        ],
        describe: (role) => roleSays(state, role),
        onSelect: (role) => state
            .apply(mutation(.setAgentRole, agent: agent, role: role))
            .ignore(),
      );
    },
  );
}

class const _RoleRow({
  required final BridgeRole role,
  required final bool chosen,
  required final int assigned,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = [
      if (role.template != null) 'template',
      if (role.template == .canManage) 'you',
      if (assigned > 0) '$assigned',
    ].join(' · ');
    return InkWell(
      onTap: onTap,
      borderRadius: .circular(WsMetrics.radius),
      child: Container(
        height: WsMetrics.rowNav + 4,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: roundedBox(chosen ? ws.selected : null),
        child: Row(
          children: [
            Expanded(
              child: Text(
                titled(role.setup.name),
                maxLines: 1,
                overflow: .ellipsis,
              ),
            ),
            Text(detail, style: smallStyle(ws.textFaint)),
          ],
        ),
      ),
    );
  }
}

class const ProtectedMark({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space1,
      children: [
        Icon(LucideIcons.lock, size: 12, color: ws.textMuted),
        Text('Protected', style: smallStyle(ws.textMuted)),
      ],
    );
  }
}

Future<void> protectTable(
  BuildContext context,
  WorkspaceState state,
  String table,
  String name,
) async {
  final shown = titled(name);
  final kept = await showDialog<List<String>>(
    context: context,
    builder: (_) => LoadedDialog(
      onError: state.readFailed,
      title: 'Protect “$shown”?',
      load: state.allowsOn(table),
      builder: (_, allows) =>
          _ProtectDialog(name: shown, roles: state.roles.value, allows: allows),
    ),
  );
  if (kept == null) return;
  await state
      .apply(mutation(.protectTable, block: table, roles: kept))
      .then<void>((_) {}, onError: (Object _) {});
}

class const _ProtectDialog({
  required final String name,
  required final List<BridgeRole> roles,
  required final Map<String, BridgeAllows> allows,
}) extends StatefulWidget {
  @override
  State<_ProtectDialog> createState() => _ProtectDialogState();
}

class _ProtectDialogState() extends State<_ProtectDialog> {
  final _kept = <String>{};

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = smallStyle(ws.textFaint);
    return ActionDialog(
      title: 'Protect “${widget.name}”?',
      actions: [
        PrimaryButton(
          label: 'Protect',
          onPressed: () => Navigator.of(context).pop([
            for (final role in widget.roles)
              if (_kept.contains(role.id)) role.id,
          ]),
        ),
      ],
      children: [
        Text(
          'It stops inheriting rights from its area. Only the Roles chosen '
          'here may change it.',
          style: TextStyle(color: ws.textMuted),
        ),
        Column(
          children: [
            for (final role in widget.roles)
              Row(
                children: [
                  Checkbox(
                    key: Key('keep ${role.id}'),
                    value:
                        role.template == .canManage || _kept.contains(role.id),
                    onChanged: role.template == .canManage
                        ? null
                        : (on) => setState(
                            () => on ?? false
                                ? _kept.add(role.id)
                                : _kept.remove(role.id),
                          ),
                  ),
                  Expanded(child: Text(role.setup.name)),
                  Text(switch (role) {
                    BridgeRole(template: .canManage) => 'always',
                    _ when _kept.contains(role.id) => allowsText(
                      widget.allows[role.id] ?? _read,
                    ),
                    _ when widget.allows[role.id]?.apply ?? false =>
                      'loses Apply here',
                    _ => allowsText(widget.allows[role.id] ?? _read),
                  }, style: faint),
                ],
              ),
          ],
        ),
        Text(
          'Reading still follows the area, and every device in this '
          'Workspace holds its content. To keep it off other people’s '
          'devices, put it in a separate Workspace.',
          style: TextStyle(color: ws.textMuted),
        ),
      ],
    );
  }
}

class const RunsAs({
  super.key,
  required final WorkspaceState state,
  required final BridgeWorkspaceAutomation automation,
}) extends StatefulWidget {
  @override
  State<RunsAs> createState() => _RunsAsState();
}

class _RunsAsState() extends State<RunsAs> {
  final _allows = <String, Map<String, BridgeAllows>>{};
  int _reads = 0;

  @override
  void initState() {
    super.initState();
    widget.state.roles.addListener(_read);
    widget.state.tables.addListener(_read);
    _read();
  }

  @override
  void didUpdateWidget(RunsAs old) {
    super.didUpdateWidget(old);
    if (old.automation != widget.automation) _read();
  }

  @override
  void dispose() {
    widget.state.roles.removeListener(_read);
    widget.state.tables.removeListener(_read);
    super.dispose();
  }

  List<(String, String)> get _needs {
    final setup = widget.automation.setup;
    final table = setup.trigger?.table;
    if (table == null) return const [];
    return [
      ('Read', table),
      for (final step in setup.steps)
        if (step.kind == .set_)
          ('Apply', table)
        else if (step.kind == .addRow && step.table != null)
          ('Apply', step.table!),
    ];
  }

  void _read() {
    final read = ++_reads;
    unawaited(() async {
      final read_ = <String, Map<String, BridgeAllows>>{};
      try {
        for (final table in {for (final (_, table) in _needs) table}) {
          read_[table] = await widget.state.allowsOn(table);
        }
      } on Object {
        return;
      }
      if (!mounted || read != _reads) return;
      setState(
        () => _allows
          ..clear()
          ..addAll(read_),
      );
    }());
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final role = widget.automation.role;
    String? missing;
    for (final (capability, table) in _needs) {
      final allows = _allows[table]?[role];
      if (allows != null && !allowed(allows, capability)) {
        final name = widget.state.tables.value.byId(table)?.name;
        missing = 'allows no $capability on ${name ?? 'a deleted Table'}';
        break;
      }
    }
    final known = _needs.isNotEmpty && _allows.isNotEmpty;
    return Row(
      spacing: WsMetrics.space3,
      children: [
        Token(
          name: 'runs as',
          label: widget.state.roleName(role),
          choices: [
            for (final listed in widget.state.roles.value)
              (
                listed.setup.name,
                listed.id == role,
                () => widget.state
                    .apply(
                      mutation(
                        .setAutomationRole,
                        automation: widget.automation.id,
                        role: listed.id,
                      ),
                    )
                    .ignore(),
              ),
          ],
        ),
        if (known)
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
