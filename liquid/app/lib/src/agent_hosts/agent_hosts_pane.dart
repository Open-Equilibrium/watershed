import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../agent/session_menus.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../menu.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/hosts.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'add_agent_host_dialog.dart';
import 'agent_hosts.dart';

typedef _Check = ({BridgeReach? reach, String? error});
typedef _VersionCheck = ({String? environment, bool on});

class const AgentHostsPane({
  super.key,
  required final AgentHostsController hosts,
  required final void Function(String? failure) saveOutcome,
  required final ValueChanged<UpdateScope?> onUpdate,
  required final Map<String?, int> Function() updates,
  final Listenable? updateNews,
}) extends StatefulWidget {
  @override
  State<AgentHostsPane> createState() => _AgentHostsPaneState();
}

class _AgentHostsPaneState() extends State<AgentHostsPane> {
  final _checks = <String?, _Check>{};

  final _checking = <String?>{};

  final _versionChecks = <String?, _VersionCheck>{};
  int _versionChanges = 0;

  late final bool _showIsolation;
  late final Timer _recheck;
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _showIsolation = !widget.hosts.value.isolationShown;
    if (_showIsolation) {
      afterBuild(() async {
        if (!mounted) return;
        try {
          await widget.hosts.noteIsolation();
        } on Object catch (error) {
          if (mounted) {
            widget.saveOutcome(
              'Could not save host setup: ${messageOf(error)}',
            );
          }
        }
      });
    }
    _recheck = Timer.periodic(const Duration(seconds: 10), (_) => _checkAll());
    _lifecycle = AppLifecycleListener(onResume: _checkAll);
    _checkAll();
  }

  @override
  void dispose() {
    _recheck.cancel();
    _lifecycle.dispose();
    super.dispose();
  }

  void _checkAll() {
    for (final address in <String?>[
      null,
      for (final host in widget.hosts.value.hosts) host.address,
    ]) {
      unawaited(_check(address));
    }
  }

  Future<void> _check(String? address) async {
    if (!_checking.add(address)) return;
    final check = await widget.hosts
        .reach(address)
        .then<_Check>(
          (reach) => (reach: reach, error: null),
          onError: (Object error) => (reach: null, error: messageOf(error)),
        );
    _checking.remove(address);
    if (!mounted) return;
    setState(() => _checks[address] = check);
    if (check.reach == .connected) {
      unawaited(widget.hosts.refreshFollows(address).catchError((Object _) {}));
      unawaited(_readVersionCheck(address));
    }
  }

  Future<void> _readVersionCheck(String? address) async {
    final changes = _versionChanges;
    final environment = widget.hosts.links.environmentOf(address);
    try {
      final versions = await widget.hosts.links
          .host(address, environment)
          .capabilitiesVersions();
      if (!mounted || changes != _versionChanges) return;
      setState(
        () => _versionChecks[address] = (
          environment: environment,
          on: versions.check,
        ),
      );
    } on Object catch (error) {
      debugPrint('Liquid could not read the version check of a host: $error');
    }
  }

  Future<void> _setVersionCheck(String? address, String name, bool on) async {
    final environment = _versionChecks[address]?.environment;
    void show(bool on) => setState(() {
      _versionChanges++;
      _versionChecks[address] = (environment: environment, on: on);
    });
    show(on);
    try {
      await widget.hosts.links
          .host(address, environment)
          .capabilitiesSetVersionCheck(on);
      _versionChanges++;
      if (mounted) widget.saveOutcome(null);
    } on Object catch (error) {
      if (!mounted) return;
      show(!on);
      widget.saveOutcome(
        'Liquid did not change the version check on $name: '
        '${messageOf(error)}',
      );
    }
  }

  AgentHostsSettings get _settings => widget.hosts.value;

  List<String?> get _ordered =>
      pinnedFirst(widget.hosts.addresses, _settings.pinned);

  SavedAgentHost? _saved(String? address) =>
      _settings.hosts.where((host) => host.address == address).firstOrNull;

  (String?, String, IconData) _named(String? address) => (
    address,
    _saved(address)?.name ?? thisMacName,
    address == null ? LucideIcons.laptop : LucideIcons.server,
  );

  Future<void> _pin(String? address, {required bool pinned}) async {
    try {
      await widget.hosts.pin(address, pinned: pinned);
      if (mounted) widget.saveOutcome(null);
    } on Object catch (error) {
      if (!mounted) return;
      final (_, name, _) = _named(address);
      widget.saveOutcome(
        'Could not ${pinned ? 'pin' : 'unpin'} $name: ${messageOf(error)}',
      );
    }
  }

  List<Widget> _versions(BuildContext context) => [
    Padding(
      padding: const .only(top: WsMetrics.space3),
      child: Semantics(
        header: true,
        child: Text(
          'New versions of MCP servers',
          style: Theme.of(context).textTheme.titleSmall
              ?.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
      ),
    ),
    Text(
      'Once a day, an agent host asks whether an MCP server with a fixed version has a newer one. It sends only the package names, to the registry this host uses.',
      style: DangerDialog.text(context),
    ),
    Column(
      children: [
        for (final (address, name, icon) in [
          for (final address in _ordered) _named(address),
        ])
          if (_versionChecks[address] case (environment: _, :final on)?)
            EntrySwitch(
              key: Key('version check $address'),
              icon: icon,
              name: name,
              label: 'Check for new versions on $name',
              on: on,
              note: _checks[address]?.reach == .connected
                  ? null
                  : _status(address),
              onChanged: _checks[address]?.reach == .connected
                  ? (on) => unawaited(_setVersionCheck(address, name, on))
                  : null,
            ),
      ],
    ),
  ];

  Future<void> _add() async {
    final added = await showDialog<SavedAgentHost>(
      context: context,
      builder: (_) => AddAgentHostDialog(hosts: widget.hosts),
    );
    if (added == null || !mounted) return;
    widget.saveOutcome(null);
    setState(() => _checks.remove(added.address));
    unawaited(_check(added.address));
  }

  Future<void> _report(Future<void> Function() change) async {
    try {
      await change();
      if (mounted) widget.saveOutcome(null);
    } on AgentHostsError catch (error) {
      if (mounted) widget.saveOutcome(error.message);
    }
  }

  Future<void> _use(String? address) =>
      _report(() => widget.hosts.use(address));

  Future<void> _remove(SavedAgentHost host) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Remove ${host.name} from this device?',
        action: 'Remove host',
        children: [
          Text(
            'This forgets its address and device token here. ${host.name} keeps this device paired as ${host.client}, until meta host revoke ${host.client} runs there.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    await _report(() => widget.hosts.remove(host));
  }

  Future<void> _follow(
    String? address,
    String host,
    BridgeFollows from,
    BridgeFollows to,
  ) async {
    if (to.workspace == from.workspace) return;
    final environment = widget.hosts.links.environmentOf(address);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => _FollowDialog(host: host, from: from, to: to),
    );
    if (confirmed != true || !mounted) return;
    await _report(
      () => widget.hosts.follow(address, to, environment: environment),
    );
  }

  Widget? _follows(String? address, String name) {
    final follows = widget.hosts.followsOf(address);
    if (follows == null) return null;
    final workspaces = widget.hosts.workspaces().all;
    final shown =
        workspaces
            .where((workspace) => workspace.workspace == follows.workspace)
            .firstOrNull ??
        BridgeFollows(workspace: follows.workspace, name: _anotherWorkspace);
    final connected = _checks[address]?.reach == .connected;
    return _FollowsButton(
      key: const Key('follows'),
      host: name,
      follows: shown,
      workspaces: workspaces,
      disabledReason: !connected
          ? '$name: ${_status(address)}'
          : widget.hosts.changing
          ? 'Wait until the change is done'
          : null,
      onChoose: (to) => _follow(address, name, shown, to),
    );
  }

  String _status(String? address) => switch (_checks[address]) {
    null => 'Connecting',
    (reach: _, error: final error?) => 'Connection failed: $error',
    (reach: .connected, error: _) => switch (_updates(address)) {
      0 => 'Connected',
      final count => 'Connected · ${countOf(count, 'provider update')}',
    },
    (reach: .hostOlder, error: _) => 'Meta-Harness is too old to connect',
    (reach: .hostNewer, error: _) => 'Newer than this Liquid',
    _ => 'Offline',
  };

  int _updates(String? address) => widget.updates()[address] ?? 0;

  Widget _row(
    BuildContext context, {
    required String? address,
    required String name,
    required bool active,
    required IconData icon,
    SavedAgentHost? host,
  }) {
    final ws = context.ws;
    final failed = _checks[address]?.error != null;
    final pinned = _settings.pinned.contains(address);
    return RowMenu(
      key: ValueKey<String?>(address),
      actions: [
        RowAction(
          'Use for threads',
          () => unawaited(_use(address)),
          enabled: !active && !widget.hosts.changing,
        ),
        RowAction(
          pinned ? 'Unpin' : 'Pin',
          () => unawaited(_pin(address, pinned: !pinned)),
        ),
        if (host case final host?) ...[
          null,
          RowAction(
            'Remove from this device…',
            () => unawaited(_remove(host)),
            danger: true,
            enabled: !widget.hosts.changing,
          ),
        ],
      ],
      builder: (context, menu, _) => Padding(
        padding: const .symmetric(vertical: WsMetrics.space2),
        child: Row(
          children: [
            Icon(icon, size: 16, color: ws.textMuted),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Column(
                crossAxisAlignment: .start,
                children: [
                  Text(name, style: compactStyle(ws.text, WsMetrics.fwMedium)),
                  _statusLine(context, address, name, failed),
                ],
              ),
            ),
            if (active)
              Container(
                margin: const .only(right: WsMetrics.space2),
                padding: const .symmetric(
                  horizontal: WsMetrics.space2,
                  vertical: WsMetrics.space1,
                ),
                decoration: roundedBox(ws.accentSubtle),
                child: Text('Used for threads', style: smallStyle(ws.accent)),
              ),
            if (_updates(address) > 0)
              Padding(
                padding: const .only(right: WsMetrics.space3),
                child: SecondaryButton(
                  label: 'Update…',
                  semanticsLabel: 'Update $name…',
                  color: ws.text,
                  onPressed: () => widget.onUpdate((address: address)),
                ),
              ),
            ?_next(address, name),
            ?_follows(address, name),
            const SizedBox(width: WsMetrics.space2),
            LiquidIconButton(
              icon: pinned ? LucideIcons.pinOff : LucideIcons.pin,
              tooltip: pinned ? 'Unpin' : 'Pin',
              semanticsLabel: pinned ? 'Unpin $name' : 'Pin $name',
              on: pinned,
              onPressed: () => unawaited(_pin(address, pinned: !pinned)),
            ),
            menu,
          ],
        ),
      ),
    );
  }

  Widget _hostRow(BuildContext context, String? address, String? active) {
    final (_, name, icon) = _named(address);
    return _row(
      context,
      address: address,
      name: name,
      active: address == active,
      icon: icon,
      host: _saved(address),
    );
  }

  Widget _statusLine(
    BuildContext context,
    String? address,
    String name,
    bool failed,
  ) {
    final ws = context.ws;
    final result = widget.hosts.capabilitiesResults.value[address];
    final style = smallStyle(
      failed
          ? ws.danger
          : switch (_checks[address]?.reach) {
              .hostOlder || .hostNewer => ws.warning,
              _ => ws.textMuted,
            },
    );
    return Column(
      crossAxisAlignment: .start,
      children: [
        Text.rich(
          TextSpan(
            text: [?address, _status(address)].join(' · '),
            children: [
              if (result != null)
                TextSpan(
                  text: ' · ${result.text}',
                  style: result.failed ? TextStyle(color: ws.danger) : null,
                ),
            ],
          ),
          style: style,
        ),
        if (result?.message case final message?)
          Text(
            message,
            style: smallStyle(result!.failed ? ws.danger : ws.warning),
          ),
        if (result?.addSets case final add?)
          Transform.translate(
            offset: const Offset(-buttonPadding, 0),
            child: Wrap(
              spacing: WsMetrics.space2,
              children: [
                SecondaryButton(
                  label: 'Add its sets to this Workspace',
                  semanticsLabel:
                      'Add the capability sets of $name to this Workspace',
                  color: ws.text,
                  onPressed: add,
                ),
                _apply(context, name, result!.apply),
              ],
            ),
          ),
      ],
    );
  }

  Widget? _next(String? address, String name) {
    final result = widget.hosts.capabilitiesResults.value[address];
    final apply = result?.apply;
    final retry = result?.retry;
    final review = result?.review;
    if (result?.addSets != null || (apply ?? retry ?? review) == null) {
      return null;
    }
    return Padding(
      padding: const .only(right: WsMetrics.space3),
      child: apply != null
          ? _apply(context, name, apply)
          : review != null
          ? SecondaryButton(
              label: 'Review',
              semanticsLabel: 'Review what changed on $name',
              color: context.ws.text,
              onPressed: review,
            )
          : SecondaryButton(
              label: 'Retry',
              icon: LucideIcons.rotateCcw,
              color: context.ws.text,
              onPressed: retry,
            ),
    );
  }

  Widget _apply(BuildContext context, String name, VoidCallback? apply) =>
      SecondaryButton(
        label: 'Apply',
        semanticsLabel: 'Apply Capabilities to $name',
        color: context.ws.text,
        onPressed: apply,
      );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      widget.hosts,
      widget.hosts.capabilitiesResults,
      ?widget.updateNews,
    ]),
    builder: (context, _) {
      final settings = widget.hosts.value;
      final active = settings.activeAddress;
      final ordered = _ordered;
      final pinned = ordered.where(settings.pinned.contains).length;
      return SingleChildScrollView(
        padding: const .fromLTRB(
          WsMetrics.space6,
          WsMetrics.space5,
          WsMetrics.space6,
          WsMetrics.space5,
        ),
        child: Column(
          crossAxisAlignment: .start,
          spacing: WsMetrics.space4,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    'Agent hosts',
                    style: Theme.of(context).textTheme.titleMedium
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                ),
                if (widget.updates().isNotEmpty)
                  SecondaryButton(
                    label: 'Update all…',
                    color: context.ws.text,
                    onPressed: () => widget.onUpdate(null),
                  ),
                GhostButton(
                  label: 'Add agent host',
                  icon: LucideIcons.plus,
                  onPressed: () => unawaited(_add()),
                ),
              ],
            ),
            if (_showIsolation)
              Column(
                crossAxisAlignment: .start,
                spacing: WsMetrics.space1,
                children: [
                  Text(
                    'Isolate the agent host before use',
                    style: TextStyle(
                      color: context.ws.warning,
                      fontWeight: WsMetrics.fwSemibold,
                    ),
                  ),
                  Text(
                    'T3 Code runs agents with Full Access inside the environment you configure. Agents can run commands and change files without asking. As the host operator, you’re responsible for isolating the environment and limiting which files and networks it can reach.',
                    style: DangerDialog.text(context),
                  ),
                  Text(
                    'Managed policies still apply. Liquid enforces Workspace rights separately.',
                    style: DangerDialog.text(context),
                  ),
                ],
              ),
            Text(
              'Each agent host follows one Workspace’s Capabilities: its instructions, skills and MCP servers. The host keeps this choice, so every device sees the same.',
              style: DangerDialog.text(context),
            ),
            for (final (index, address) in ordered.indexed) ...[
              if (pinned > 0 && index == 0)
                const SettingsSectionTitle('Pinned'),
              if (pinned > 0 && index == pinned)
                const SettingsSectionTitle('Other agent hosts'),
              _hostRow(context, address, active),
            ],
            if (_versionChecks.isNotEmpty) ..._versions(context),
          ],
        ),
      );
    },
  );
}

class const _FollowsButton({
  super.key,
  required final String host,
  required final BridgeFollows follows,
  required final List<BridgeFollows> workspaces,
  required final String? disabledReason,
  required final Future<void> Function(BridgeFollows to) onChoose,
}) extends StatefulWidget {
  @override
  State<_FollowsButton> createState() => _FollowsButtonState();
}

class _FollowsButtonState() extends State<_FollowsButton> {
  final _focus = FocusNode(debugLabel: 'Follows');

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  void _choose(BridgeFollows to) {
    _focus.requestFocus();
    unawaited(widget.onChoose(to));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = widget.disabledReason == null;
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space2,
      children: [
        ExcludeSemantics(
          child: Text('Follows', style: smallStyle(ws.textMuted)),
        ),
        MenuButton<BridgeFollows>(
          enabled: enabled,
          end: true,
          entries: (choose) => [
            const MenuHeading('Follow the Capabilities of'),
            for (final workspace in widget.workspaces)
              MenuRow(
                label: workspace.name,
                checked: workspace.workspace == widget.follows.workspace,
                onTap: () => choose(workspace),
              ),
          ],
          onSelected: _choose,
          trigger: (open) => SecondaryButton(
            label: widget.follows.name,
            color: ws.text,
            focusNode: _focus,
            semanticsLabel: '${widget.host} follows ${widget.follows.name}',
            onPressed: open,
            disabledReason: widget.disabledReason,
          ),
        ),
      ],
    );
  }
}

class const _FollowDialog({
  required final String host,
  required final BridgeFollows from,
  required final BridgeFollows to,
}) extends StatefulWidget {
  @override
  State<_FollowDialog> createState() => _FollowDialogState();
}

class _FollowDialogState() extends State<_FollowDialog> {
  final _main = FocusNode(debugLabel: 'Follow');

  @override
  void initState() {
    super.initState();
    afterBuild(_main.requestFocus);
  }

  @override
  void dispose() {
    _main.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final (host, to) = (widget.host, widget.to.name);
    final known = widget.from.name != _anotherWorkspace;
    final from = known ? '${widget.from.name}’s' : 'another Workspace’s';
    final keeps = known ? widget.from.name : 'That Workspace';
    return ActionDialog(
      title: 'Make $host follow $to?',
      cancelled: false,
      actions: [
        PrimaryButton(
          label: 'Follow $to',
          focusNode: _main,
          onPressed: () => Navigator.of(context).pop(true),
        ),
      ],
      children: [
        Text(
          '$host gets $to’s instructions, skills and MCP servers in place of $from. $keeps keeps its Capabilities. Values under env and headers stay on $host.',
          style: DangerDialog.text(context),
        ),
      ],
    );
  }
}

const _anotherWorkspace = 'another Workspace';
