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
import 'setting_menu.dart';

class GitHubAccountsSection extends HostPane {
  const GitHubAccountsSection({super.key, required super.host});

  @override
  State<GitHubAccountsSection> createState() => _GitHubAccountsSectionState();
}

abstract class _AccountsState<W extends HostPane> extends HostPaneState<W> {
  List<BridgeGitHubAccountHost>? _hosts;
  String? _problem;
  var _busy = false;
  var _revealed = false;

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

  String _named(BridgeGitHubAccountHost host, String login) {
    if (_revealed) return login;
    final at = host.logins.indexOf(login);
    return at < 0 ? 'Hidden account' : 'Account ${at + 1}';
  }

  Widget get _reveal => LiquidIconButton(
    icon: _revealed ? LucideIcons.eyeOff : LucideIcons.eye,
    tooltip: _revealed ? 'Hide GitHub accounts' : 'Reveal GitHub accounts',
    onPressed: () => setState(() => _revealed = !_revealed),
  );

  String? _blocked(BridgeGitHubAccountHost host) => _busy
      ? _waiting
      : host.off
      ? 'GitHub is off on ${host.host}'
      : null;

  Widget _picker(
    BridgeGitHubAccountHost host,
    String title,
    String shown,
    List<(String?, String, bool)> choices,
    ValueChanged<String?> onChosen,
  ) => SettingMenu(
    title: title,
    shown: shown,
    disabledReason: _blocked(host),
    entries: (choose) => [
      for (final (account, name, checked) in choices)
        MenuRow(
          label: name,
          checked: checked,
          onTap: () => choose(() => onChosen(account)),
        ),
    ],
  );
}

class _GitHubAccountsSectionState
    extends _AccountsState<GitHubAccountsSection> {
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
          control: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: WsMetrics.space2,
            children: [
              if (hosts?.isNotEmpty ?? false) _reveal,
              SecondaryButton(
                label: 'Rescan',
                onPressed: _busy ? null : () => unawaited(_wait(read)),
                disabledReason: _waiting,
              ),
            ],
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
      final login? => 'Active gh account (${_named(host, login)})',
      null => 'Active gh account',
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space3,
      children: [
        _line(
          Text(host.host, style: uiStyle(ws.text, WsMetrics.fwMedium)),
          Tooltip(
            message: 'Use GitHub on ${host.host}',
            child: SettingSwitch(
              value: !host.off,
              onChanged: _busy
                  ? null
                  : (on) => _save(
                      (backend) =>
                          backend.setGithubHost(host.host, enabled: on),
                    ),
            ),
          ),
        ),
        if (host.logins case [final only])
          Text('Signed in as ${_named(host, only)}', style: muted),
        if (several)
          _line(
            Text('Default account', style: muted),
            _picker(
              host,
              'GitHub account for ${host.host}',
              stale || chosen == null ? active : _named(host, chosen),
              [
                (null, active, stale || chosen == null),
                for (final login in host.logins)
                  (login, _named(host, login), !stale && login == chosen),
              ],
              (login) => _save(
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
            '${_named(host, account)} can’t be used: '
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

    final reason =
        _blocked(host) ??
        (!several
            ? 'Sign in with another login first'
            : host.candidates.isEmpty
            ? 'No other owner or repository of your projects is on ${host.host}'
            : null);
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
        _picker(
          host,
          'GitHub account for $name on ${host.host}',
          _named(host, account),
          [
            for (final login in host.logins)
              (login, _named(host, login), login == account),
          ],
          (login) => _saveRule(host, kind, name, login),
        ),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Remove override for $name',
          onPressed: _blocked(host) == null
              ? () => _saveRule(host, kind, name, null)
              : null,
          disabledReason: _blocked(host),
        ),
      ],
    );
  }
}

class ProjectAccounts extends HostPane {
  const ProjectAccounts({
    super.key,
    required super.host,
    required this.builder,
  });

  final Widget Function(
    BuildContext context,
    Widget? Function(String root) accountOf,
  )
  builder;

  @override
  State<ProjectAccounts> createState() => _ProjectAccountsState();
}

class _ProjectAccountsState extends _AccountsState<ProjectAccounts> {
  String? _saved;

  @override
  Widget build(BuildContext context) => widget.builder(context, _rowOf);

  void _choose(
    BridgeGitHubAccountHost host,
    BridgeAccountProject project,
    String? account,
  ) {
    _saved = project.root;
    _saveRule(
      host,
      BridgeAccountRuleKind.repository,
      project.repository,
      account,
    );
  }

  Widget? _rowOf(String root) {
    for (final host in _hosts ?? const <BridgeGitHubAccountHost>[]) {
      for (final project in host.projects) {
        if (project.root == root) return _row(host, project);
      }
    }
    return null;
  }

  Widget? _row(BridgeGitHubAccountHost host, BridgeAccountProject project) {
    final BridgeAccountProject(:root, :repository, :inherited) = project;
    final rule = host.overrides
        .where(
          (rule) =>
              rule.kind == BridgeAccountRuleKind.repository &&
              rule.name == repository,
        )
        .firstOrNull;
    if (host.logins.length < 2 && rule == null) return null;
    final stale = rule != null && !rule.signedIn;
    final chosen = stale ? null : rule?.account;
    final standard = inherited == null
        ? 'Default'
        : 'Default (${_named(host, inherited)})';
    final variable = host.environmentVariable;
    final owner = repository.split('/').first;
    return SettingRow(
      title: projectAccountText.title,
      description: variable != null
          ? '$variable is set on the server, so it overrides this choice until '
                'it is unset.'
          : stale
          ? 'The chosen login is no longer signed in, so the default account '
                'is used.'
          : 'The login pull requests in $repository are read and written as. '
                'Default follows the $owner owner in Source control settings.',
      control: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space3,
        children: [
          _reveal,
          if (stale)
            SecondaryButton(
              label: 'Clear override',
              onPressed: _busy ? null : () => _choose(host, project, null),
              disabledReason: _waiting,
            ),
          _picker(
            host,
            'GitHub account for $repository',
            chosen == null ? standard : _named(host, chosen),
            [
              (null, standard, chosen == null),
              for (final login in host.logins)
                (login, _named(host, login), login == chosen),
            ],
            (login) => _choose(host, project, login),
          ),
        ],
      ),
      below: switch (_problem) {
        final problem? when _saved == root => WarningNotice(
          problem,
          danger: true,
        ),
        _ => null,
      },
    );
  }
}

const _waiting = 'Wait until the accounts are up to date';

const githubAccountsText = SettingText(
  'GitHub accounts',
  'Choose which gh login each GitHub host uses, or turn a host off.',
);

const projectAccountText = SettingText(
  'GitHub account',
  'The login a project’s pull requests are read and written as.',
);
