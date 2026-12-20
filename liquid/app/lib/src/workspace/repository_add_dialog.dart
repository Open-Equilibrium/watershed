import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_add_model.dart';
import 'workspace_state.dart';

const _noCheckout = 'No checkout here · Clone';

Future<void> showRepositoryAddDialog(
  BuildContext context, {
  required SessionState sessions,
  required WorkspaceState workspace,
  required String area,
  bool checkGitHub = false,
}) async {
  final model = RepositoryAddModel(
    sessions: sessions,
    workspace: workspace,
    area: area,
    checkGitHub: checkGitHub,
  );
  unawaited(model.load());
  await showDialog<void>(
    context: context,
    builder: (_) => RepositoryAddDialog(model: model),
  );
  model.dispose();
}

class RepositoryAddDialog extends StatefulWidget {
  const RepositoryAddDialog({super.key, required this.model});

  final RepositoryAddModel model;

  @override
  State<RepositoryAddDialog> createState() => _RepositoryAddDialogState();
}

class _RepositoryAddDialogState extends State<RepositoryAddDialog> {
  final _search = FocusNode(debugLabel: 'Repository search');
  final _rows = <String, FocusNode>{};
  final _folder = TextEditingController();
  var _order = <String>[];
  var _changingFolder = false;
  var _closed = false;

  @override
  void initState() {
    super.initState();
    widget.model.addListener(_closeWhenDone);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _search.requestFocus();
    });
  }

  @override
  void dispose() {
    widget.model.removeListener(_closeWhenDone);
    _search.dispose();
    for (final node in _rows.values) {
      node.dispose();
    }
    _folder.dispose();
    super.dispose();
  }

  bool _isDown(KeyEvent event) =>
      event is KeyDownEvent && event.logicalKey == LogicalKeyboardKey.arrowDown;

  KeyEventResult _focusFirstRow() {
    if (_order.isEmpty) return KeyEventResult.ignored;
    _nodeFor(_order.first).requestFocus();
    return KeyEventResult.handled;
  }

  void _closeWhenDone() {
    if (!widget.model.done || _closed || !mounted) return;
    _closed = true;
    Navigator.of(context).pop();
  }

  FocusNode _nodeFor(String key) =>
      _rows.putIfAbsent(key, () => FocusNode(debugLabel: key));

  void _move(String key, int step) {
    final at = _order.indexOf(key) + step;
    if (at < 0) {
      _search.requestFocus();
    } else if (at < _order.length) {
      _nodeFor(_order[at]).requestFocus();
    }
  }

  KeyEventResult _rowKey(String id, KeyEvent event, VoidCallback toggle) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final pressed = event.logicalKey;
    if (pressed == LogicalKeyboardKey.space) {
      toggle();
    } else if (pressed == LogicalKeyboardKey.arrowDown) {
      _move(id, 1);
    } else if (pressed == LogicalKeyboardKey.arrowUp) {
      _move(id, -1);
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final model = widget.model;
    return ListenableBuilder(
      listenable: model,
      builder: (context, _) {
        final ws = context.ws;
        final host = model.readThroughHost;
        final blocked = model.blocked;
        final options = <Widget>[];
        final order = <String>[];
        _options(context, model, options, order);
        _order = order;
        return ActionDialog(
          key: const Key('add repository dialog'),
          title: 'Add GitHub repository',
          actions: [
            PrimaryButton(
              key: const Key('add repositories'),
              label: model.addLabel,
              onPressed: blocked == null ? () => unawaited(model.add()) : null,
              disabledReason: blocked,
            ),
          ],
          children: [
            Text(
              'Liquid keeps only the repository’s name in the Workspace. Its pull requests, issues and branches are read from GitHub when you open them and stay on this device until Liquid quits; nothing is written to GitHub.',
              style: _muted(ws),
            ),
            _readThrough(context, model, host),
            if (host != null) ..._status(context, model, host),
            Focus(
              onKeyEvent: (_, event) =>
                  _isDown(event) ? _focusFirstRow() : KeyEventResult.ignored,
              child: TextField(
                key: const Key('repository search'),
                focusNode: _search,
                onChanged: model.setQuery,
                style: const TextStyle(fontSize: WsMetrics.fsCompact),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: 'Search your projects’ repositories',
                  prefixIcon: Icon(
                    LucideIcons.search,
                    size: WsMetrics.iconSm,
                    color: ws.textFaint,
                  ),
                  prefixIconConstraints: const BoxConstraints(minWidth: 28),
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(WsMetrics.radius),
                  ),
                ),
              ),
            ),
            ...options,
            if (model.clonePick != null || model.cloning.isNotEmpty)
              _folderRow(context, model),
          ],
        );
      },
    );
  }

  TextStyle _muted(WsPalette ws) =>
      TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);

  Widget _readThrough(
    BuildContext context,
    RepositoryAddModel model,
    RepositoryHost? host,
  ) {
    final ws = context.ws;
    return Row(
      children: [
        Text(
          'Read through',
          style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
        ),
        const SizedBox(width: WsMetrics.space3),
        MenuButton<String>(
          key: const Key('read through'),
          onSelected: model.chooseHost,
          entries: (choose) => [
            for (final candidate in model.hosts)
              MenuRow(
                key: Key('read through ${candidate.name}'),
                icon: LucideIcons.laptop,
                label: candidate.name,
                detail: _statusOf(candidate),
                checked: candidate.environment == model.environment,
                disabledReason: candidate.checkout ? null : _noCheckout,
                onTap: candidate.checkout
                    ? () => choose(candidate.environment)
                    : null,
              ),
          ],
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                LucideIcons.laptop,
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
              const SizedBox(width: WsMetrics.space2),
              Text(
                host?.name ?? '',
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              ),
              Icon(
                LucideIcons.chevronDown,
                size: WsMetrics.iconSm,
                color: ws.textFaint,
              ),
            ],
          ),
        ),
      ],
    );
  }

  String _statusOf(RepositoryHost host) => host.signedIn
      ? 'Signed in to GitHub as ${host.status?.login ?? ''}'
      : switch (host.status?.state) {
          BridgeGitHubState.signedOut => 'Not signed in to GitHub',
          BridgeGitHubState.cliMissing => 'GitHub CLI is missing',
          _ => 'Can’t tell if signed in',
        };

  List<Widget> _status(
    BuildContext context,
    RepositoryAddModel model,
    RepositoryHost host,
  ) {
    final ws = context.ws;
    final fixes = model.fixes;
    return [
      if (host.signedIn)
        Row(
          children: [
            Icon(LucideIcons.check, size: WsMetrics.iconMd, color: ws.success),
            const SizedBox(width: WsMetrics.space2),
            Text(
              'Signed in to GitHub as ${host.status?.login ?? ''}',
              style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
            ),
          ],
        )
      else
        WarningNotice(_notSignedIn(host)),
      if (host.problem case final problem?)
        WarningNotice('Can’t read ${host.name}: $problem', danger: true),
      if (fixes.isNotEmpty)
        FittedBox(
          fit: BoxFit.scaleDown,
          alignment: AlignmentDirectional.centerStart,
          child: Segments<RepositoryFix>(
            options: fixes,
            selected: model.fix!,
            onSelect: model.chooseFix,
          ),
        ),
    ];
  }

  String _notSignedIn(RepositoryHost host) => switch (host.status?.state) {
    BridgeGitHubState.signedOut =>
      'GitHub is not signed in on ${host.name}, so it can’t read repositories.',
    BridgeGitHubState.cliMissing =>
      'GitHub CLI is missing on ${host.name}, so it can’t read repositories.',
    _ => 'Can’t tell if GitHub is signed in on ${host.name}.',
  };

  void _options(
    BuildContext context,
    RepositoryAddModel model,
    List<Widget> out,
    List<String> order,
  ) {
    final ws = context.ws;
    final heading = TextStyle(
      color: ws.textMuted,
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwSemibold,
    );
    if (!model.loaded) {
      out.add(const LoadingRow());
      return;
    }
    final query = model.query.trim();
    final projects = model.visibleProjects;
    final typed = model.typed;
    final noProjects = model.projects.isEmpty;
    if (noProjects && query.isEmpty) {
      out.addAll([
        Text('No GitHub repositories in your projects yet', style: heading),
        Text('Type owner/name to clone one.', style: _muted(ws)),
      ]);
      return;
    }
    if (projects.isNotEmpty) {
      out.add(Text('From your projects', style: heading));
    }
    for (final project in projects) {
      final added = model.isAdded(project.key);
      final checked = model.checked.contains(project.key);
      final note = added
          ? 'Already added'
          : 'on ${project.hosts.map((host) => host.name).join(' and ')}';
      order.add(project.key);
      out.add(
        _option(
          context,
          model,
          key: project.key,
          label: '${project.repository.owner}/${project.repository.name}',
          note: note,
          checked: checked,
          disabled: added,
        ),
      );
    }
    if (typed != null && !model.hasProject(keyOf(typed))) {
      out.add(
        Text(
          'You don’t have ${typed.owner}/${typed.name}. Clone it to work on it here.',
          style: _muted(ws),
        ),
      );
      out.add(Text('Not in your projects', style: heading));
      if (model.searching) {
        out.add(const LoadingRow());
      } else if (model.found?.repository case final repository?) {
        final name = repositoryOf(repository.nameWithOwner);
        if (name != null) {
          final key = keyOf(name);
          final added = model.isAdded(key);
          order.add(key);
          out.add(
            _option(
              context,
              model,
              key: key,
              label: repository.nameWithOwner,
              note: added
                  ? 'Already added'
                  : '${repository.renamed ? 'Renamed on GitHub · ' : ''}Clone to ${model.readThroughHost?.name ?? ''}',
              checked: model.checked.contains(key),
              disabled: added,
            ),
          );
        }
      } else if (model.found?.reason case final reason?) {
        out.add(
          Text(
            _problemOf(reason, model.found?.detail, model.readThroughHost),
            style: _muted(ws),
          ),
        );
      }
    }
    if (projects.isEmpty && typed == null && query.isNotEmpty) {
      out.add(Text('No results', style: _muted(ws)));
    }
  }

  String _problemOf(
    BridgeReadProblem reason,
    String? detail,
    RepositoryHost? host,
  ) {
    final name = host?.name ?? 'this host';
    return switch (reason) {
      BridgeReadProblem.notFound || BridgeReadProblem.noAccess =>
        'Not found or no access${detail == null ? '' : ' · $detail'}',
      BridgeReadProblem.rateLimited =>
        'GitHub’s rate limit is reached. Try again later.',
      BridgeReadProblem.signedOut => 'GitHub is not signed in on $name.',
      BridgeReadProblem.cliMissing => 'GitHub CLI is missing on $name.',
      BridgeReadProblem.unreachable => 'Can’t reach $name.',
      BridgeReadProblem.other => detail ?? 'GitHub could not look it up.',
    };
  }

  Widget _option(
    BuildContext context,
    RepositoryAddModel model, {
    required String key,
    required String label,
    required String note,
    required bool checked,
    required bool disabled,
  }) {
    final node = _nodeFor(key);
    final cloningNow = model.cloning.contains(key);
    final failure = model.failures[key];
    return _RepositoryOption(
      key: Key('repository $key'),
      focus: node,
      label: label,
      note: note,
      spoken:
          '$label, $note, ${disabled
              ? 'dimmed'
              : checked
              ? 'checked'
              : 'not checked'}',
      checked: disabled ? false : checked,
      disabled: disabled,
      busy: cloningNow,
      error: failure,
      onTap: disabled ? null : () => model.toggle(key),
      onKey: (event) => _rowKey(key, event, () => model.toggle(key)),
    );
  }

  Widget _folderRow(BuildContext context, RepositoryAddModel model) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        Row(
          children: [
            Text(
              'Clone into',
              style: TextStyle(
                color: ws.textMuted,
                fontSize: WsMetrics.fsSmall,
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Text(
                model.folder.isEmpty ? 'No folder yet' : model.folder,
                key: const Key('clone folder'),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              ),
            ),
            GhostButton(
              label: 'Change…',
              onPressed: () => setState(() {
                _changingFolder = true;
                _folder.text = model.folder;
              }),
            ),
          ],
        ),
        if (_changingFolder)
          TextField(
            key: const Key('clone folder field'),
            controller: _folder,
            onChanged: model.setFolder,
            style: const TextStyle(fontSize: WsMetrics.fsCompact),
            decoration: const InputDecoration(isDense: true),
          ),
      ],
    );
  }
}

class _RepositoryOption extends StatelessWidget {
  const _RepositoryOption({
    super.key,
    required this.focus,
    required this.label,
    required this.note,
    required this.spoken,
    required this.checked,
    required this.disabled,
    required this.busy,
    required this.onTap,
    required this.onKey,
    this.error,
  });

  final FocusNode focus;
  final String label;
  final String note;
  final String spoken;
  final bool checked;
  final bool disabled;
  final bool busy;
  final String? error;
  final VoidCallback? onTap;
  final KeyEventResult Function(KeyEvent event) onKey;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = disabled;
    return Semantics(
      container: true,
      excludeSemantics: true,
      label: spoken,
      checked: checked,
      enabled: !disabled,
      child: ListenableBuilder(
        listenable: focus,
        builder: (context, _) => Focus(
          focusNode: focus,
          onKeyEvent: (_, event) => onKey(event),
          child: InkWell(
            onTap: onTap,
            child: Container(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space2,
                vertical: WsMetrics.space2,
              ),
              decoration: BoxDecoration(
                color: focus.hasFocus ? ws.subtle : null,
                borderRadius: BorderRadius.circular(WsMetrics.radius),
              ),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Icon(
                    checked ? LucideIcons.squareCheck : LucideIcons.square,
                    size: WsMetrics.iconMd,
                    color: faint ? ws.textFaint : ws.accent,
                  ),
                  const SizedBox(width: WsMetrics.space3),
                  Icon(
                    LucideIcons.folderGit,
                    size: WsMetrics.iconMd,
                    color: faint ? ws.textFaint : ws.textMuted,
                  ),
                  const SizedBox(width: WsMetrics.space3),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: WsMetrics.fsUi,
                            color: faint ? ws.textFaint : ws.text,
                          ),
                        ),
                        Text(
                          note,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: WsMetrics.fsSmall,
                            color: ws.textFaint,
                          ),
                        ),
                        if (error case final error?)
                          Text(
                            error,
                            style: TextStyle(
                              fontSize: WsMetrics.fsSmall,
                              color: ws.danger,
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (busy)
                    SizedBox(
                      width: 14,
                      height: 14,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: ws.textMuted,
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
