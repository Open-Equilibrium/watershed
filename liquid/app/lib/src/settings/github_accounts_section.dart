import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/github_accounts.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class GitHubAccountsSection extends HostPane {
  const GitHubAccountsSection({super.key, required super.host});

  @override
  State<GitHubAccountsSection> createState() => _GitHubAccountsSectionState();
}

class _GitHubAccountsSectionState extends HostPaneState<GitHubAccountsSection> {
  List<BridgeGitHubAccountHost>? _hosts;
  String? _problem;
  var _busy = false;

  @override
  Future<void> read() async {
    try {
      final hosts = await widget.host.githubAccounts();
      if (!mounted) return;
      setState(() {
        _hosts = hosts;
        _problem = null;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => _problem = 'Could not read the GitHub accounts: $error');
    }
  }

  Future<void> _wait(Future<void> Function() work) async {
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      await work();
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not save the GitHub account: $error');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _save(Future<void> Function(HostBackend host) write) => unawaited(
    _wait(() async {
      await queue(write);
      await read();
    }),
  );

  void _saveRule(
    BridgeGitHubAccountHost host,
    BridgeAccountRuleKind kind,
    String name,
    String? account,
  ) => _save(
    (backend) =>
        backend.setGithubAccountOverride(host.host, kind, name, account),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final hosts = _hosts;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space3,
      children: [
        SettingRow.text(
          githubAccountsText,
          control: SecondaryButton(
            label: 'Rescan',
            onPressed: _busy ? null : () => unawaited(_wait(read)),
            disabledReason: _waiting,
          ),
        ),
        if (hosts == null && _problem == null)
          const LoadingRow()
        else if (hosts != null && hosts.isEmpty)
          Text(
            'Sign in with gh auth login on the server host, then rescan to '
            'choose accounts here.',
            style: compactStyle(ws.textMuted),
          ),
        for (final host in hosts ?? const <BridgeGitHubAccountHost>[])
          _host(ws, host),
        if (_problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }

  Widget _host(WsPalette ws, BridgeGitHubAccountHost host) {
    final muted = compactStyle(ws.textMuted);
    final warning = compactStyle(ws.warning);
    final several = host.logins.length > 1;
    final chosen = host.defaultAccount;
    final stale = chosen != null && !host.logins.contains(chosen);
    final active = switch (host.active) {
      final login? => 'Active gh account ($login)',
      null => 'Active gh account',
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space3,
      children: [
        Text(host.host, style: uiStyle(ws.text, WsMetrics.fwMedium)),
        if (host.logins case [final only])
          Text('Signed in as $only', style: muted),
        if (several)
          _line(
            Text('Default account', style: muted),
            _AccountPicker(
              label: 'GitHub account for ${host.host}',
              shown: stale || chosen == null ? active : chosen,
              enabled: !_busy,
              choices: [
                (null, active, stale || chosen == null),
                for (final login in host.logins)
                  (login, login, !stale && login == chosen),
              ],
              onChosen: (login) => _save(
                (backend) => backend.setGithubDefaultAccount(host.host, login),
              ),
            ),
          ),
        if (stale)
          _line(
            Text(
              'The chosen login is no longer signed in, so the active gh login '
              'is used.',
              style: warning,
            ),
            SecondaryButton(
              label: 'Use active login',
              onPressed: _busy
                  ? null
                  : () => _save(
                      (backend) =>
                          backend.setGithubDefaultAccount(host.host, null),
                    ),
              disabledReason: _waiting,
            ),
          ),
        for (final BridgeBrokenAccount(:account, :error) in host.broken)
          Text(
            '$account can’t be used: '
            '${error ?? 'gh reports this login as invalid.'}',
            style: muted,
          ),
        if (several || host.overrides.isNotEmpty) ...[
          _line(Text('Overrides', style: muted), _add(host, several)),
          if (host.overrides.isEmpty)
            Text(
              'Every repository uses the default account. Add an override to '
              'use another login for one owner or repository.',
              style: muted,
            ),
          for (final override in host.overrides) _override(ws, host, override),
        ],
        if (host.environmentVariable case final variable?)
          Text(
            '$variable is set on the server, so it overrides the account '
            'chosen here until it is unset.',
            style: warning,
          ),
        const SizedBox(height: WsMetrics.space3),
      ],
    );
  }

  Widget _line(Widget text, Widget control) => Row(
    spacing: WsMetrics.space3,
    children: [
      Expanded(child: text),
      control,
    ],
  );

  Widget _add(BridgeGitHubAccountHost host, bool several) {
    List<MenuEntry> group(
      String heading,
      IconData icon,
      BridgeAccountRuleKind kind,
      ValueChanged<BridgeAccountCandidate> choose,
    ) {
      final found = host.candidates.where((one) => one.kind == kind);
      return [
        if (found.isNotEmpty) MenuHeading(heading),
        for (final one in found)
          MenuRow(label: one.name, icon: icon, onTap: () => choose(one)),
      ];
    }

    final reason = _busy
        ? _waiting
        : !several
        ? 'Sign in with another login first'
        : host.candidates.isEmpty
        ? 'No other owner or repository of your projects is on ${host.host}'
        : null;
    return MenuButton<BridgeAccountCandidate>(
      end: true,
      trigger: (open) => SecondaryButton(
        label: 'Add override',
        icon: LucideIcons.plus,
        onPressed: reason == null ? open : null,
        disabledReason: reason,
      ),
      entries: (choose) => [
        ...group(
          'Repository owners',
          LucideIcons.layers,
          BridgeAccountRuleKind.owner,
          choose,
        ),
        ...group(
          'Repositories',
          LucideIcons.bookText,
          BridgeAccountRuleKind.repository,
          choose,
        ),
      ],
      onSelected: (one) =>
          _saveRule(host, one.kind, one.name, one.account ?? host.logins.first),
    );
  }

  Widget _override(
    WsPalette ws,
    BridgeGitHubAccountHost host,
    BridgeAccountOverride override,
  ) {
    final BridgeAccountOverride(:kind, :name, :account, :signedIn) = override;
    final owner = kind == BridgeAccountRuleKind.owner;
    return Row(
      key: ValueKey((host.host, kind, name)),
      spacing: WsMetrics.space3,
      children: [
        Icon(
          owner ? LucideIcons.layers : LucideIcons.bookText,
          size: WsMetrics.iconMd,
          color: ws.textMuted,
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(name, maxLines: 1, overflow: TextOverflow.ellipsis),
              if (!signedIn)
                Text(
                  'This login is no longer signed in, so $name uses the '
                  'default account.',
                  style: smallStyle(ws.warning),
                )
              else if (owner)
                Text(
                  'All of this owner’s repositories',
                  style: smallStyle(ws.textMuted),
                ),
            ],
          ),
        ),
        _AccountPicker(
          label: 'GitHub account for $name on ${host.host}',
          shown: account,
          enabled: !_busy,
          choices: [
            for (final login in host.logins) (login, login, login == account),
          ],
          onChosen: (login) => _saveRule(host, kind, name, login),
        ),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Remove override for $name',
          onPressed: _busy ? null : () => _saveRule(host, kind, name, null),
          disabledReason: _waiting,
        ),
      ],
    );
  }
}

class _AccountPicker extends StatelessWidget {
  const _AccountPicker({
    required this.label,
    required this.shown,
    required this.enabled,
    required this.choices,
    required this.onChosen,
  });

  final String label;
  final String shown;
  final bool enabled;
  final List<(String?, String, bool)> choices;
  final ValueChanged<String?> onChosen;

  @override
  Widget build(BuildContext context) => MenuButton<(String?,)>(
    end: true,
    enabled: enabled,
    trigger: (open) => SecondaryButton(
      label: shown,
      semanticsLabel: '$label, $shown',
      icon: LucideIcons.chevronsUpDown,
      onPressed: open,
      disabledReason: _waiting,
    ),
    entries: (choose) => [
      for (final (account, name, checked) in choices)
        MenuRow(label: name, checked: checked, onTap: () => choose((account,))),
    ],
    onSelected: (picked) => onChosen(picked.$1),
  );
}

const _waiting = 'Wait until the accounts are up to date';

const githubAccountsText = SettingText(
  'GitHub accounts',
  'Choose which gh login each GitHub host uses.',
);
