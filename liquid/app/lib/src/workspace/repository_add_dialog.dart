import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/github_remote.dart';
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
  String? parent,
  bool Function()? here,
}) async {
  final model = RepositoryAddModel(
    sessions: sessions,
    workspace: workspace,
    area: area,
    parent: parent,
    here: here,
  );
  unawaited(model.load());
  await showDialog<void>(
    context: context,
    builder: (_) => RepositoryAddDialog(model: model),
  );
  model.dispose();
}

class const RepositoryAddDialog({
  super.key,
  required final RepositoryAddModel model,
}) extends StatefulWidget {
  @override
  State<RepositoryAddDialog> createState() => _RepositoryAddDialogState();
}

class _RepositoryAddDialogState() extends State<RepositoryAddDialog> {
  final _search = FocusNode(debugLabel: 'Repository search');
  final _rows = <String, FocusNode>{};
  final _folder = TextEditingController();
  final _order = <String>[];
  var _changingFolder = false;
  var _closed = false;

  RepositoryAddModel get _model => widget.model;

  @override
  void initState() {
    super.initState();
    _model.addListener(_closeWhenDone);
    afterBuild(_search.requestFocus);
  }

  @override
  void dispose() {
    _model.removeListener(_closeWhenDone);
    _search.dispose();
    for (final node in _rows.values) {
      node.dispose();
    }
    _folder.dispose();
    super.dispose();
  }

  bool _isDown(KeyEvent event) =>
      event is KeyDownEvent && event.logicalKey == .arrowDown;

  KeyEventResult _focusFirstRow() {
    if (_order.isEmpty) return .ignored;
    _nodeFor(_order.first).requestFocus();
    return .handled;
  }

  void _closeWhenDone() {
    if (!_model.done || _closed || !mounted) return;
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
      return .ignored;
    }
    final pressed = event.logicalKey;
    if (pressed == .space) {
      toggle();
    } else if (pressed == .arrowDown) {
      _move(id, 1);
    } else if (pressed == .arrowUp) {
      _move(id, -1);
    } else {
      return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _model,
    builder: (context, _) {
      final ws = context.ws;
      final host = _model.readThroughHost;
      final blocked = _model.blocked;
      _order.clear();
      return ActionDialog(
        key: const Key('add repository dialog'),
        title: 'Add GitHub repository',
        actions: [
          PrimaryButton(
            key: const Key('add repositories'),
            label: _model.addLabel,
            onPressed: blocked == null ? () => unawaited(_model.add()) : null,
            disabledReason: blocked,
          ),
        ],
        children: [
          Text(
            'Liquid keeps only the repository’s name in the Workspace. Its pull requests, issues and branches are read from GitHub when you open them and stay on this device until Liquid quits; nothing is written to GitHub.',
            style: _muted,
          ),
          _readThrough(host),
          if (host != null) ..._status(host),
          Focus(
            onKeyEvent: (_, event) =>
                _isDown(event) ? _focusFirstRow() : .ignored,
            child: TextField(
              key: const Key('repository search'),
              focusNode: _search,
              onChanged: _model.setQuery,
              style: const TextStyle(fontSize: WsMetrics.fsCompact),
              decoration: InputDecoration(
                isDense: true,
                hintText: 'Search your projects’ repositories',
                prefixIcon: SmallIcon(LucideIcons.search, ws.textFaint),
                prefixIconConstraints: const BoxConstraints(minWidth: 28),
                border: OutlineInputBorder(
                  borderRadius: .circular(WsMetrics.radius),
                ),
              ),
            ),
          ),
          ..._options(),
          if (_model.clonePick != null || _model.cloning.isNotEmpty)
            _folderRow(),
        ],
      );
    },
  );

  TextStyle get _muted => compactStyle(context.ws.textMuted);

  Widget _readThrough(RepositoryHost? host) {
    final ws = context.ws;
    return Row(
      children: [
        Text('Read through', style: smallStyle(ws.textMuted)),
        const SizedBox(width: WsMetrics.space3),
        MenuButton<String>(
          key: const Key('read through'),
          onSelected: _model.chooseHost,
          entries: (choose) => [
            for (final candidate in _model.hosts)
              MenuRow(
                key: Key('read through ${candidate.name}'),
                icon: LucideIcons.laptop,
                label: candidate.name,
                detail: candidate.checkout ? _statusOf(candidate) : _noCheckout,
                checked: candidate.environment == _model.environment,
                onTap: () => choose(candidate.environment),
              ),
          ],
          child: Row(
            mainAxisSize: .min,
            children: [
              Icon(
                LucideIcons.laptop,
                size: WsMetrics.iconMd,
                color: ws.textMuted,
              ),
              const SizedBox(width: WsMetrics.space2),
              Text(host?.name ?? '', style: uiStyle(ws.text)),
              SmallIcon(LucideIcons.chevronDown, ws.textFaint),
            ],
          ),
        ),
      ],
    );
  }

  String _statusOf(RepositoryHost host) => host.signedIn
      ? 'Signed in to GitHub as ${host.status?.login ?? ''}'
      : switch (host.status?.state) {
          .signedOut => 'Not signed in to GitHub',
          .cliMissing => 'GitHub CLI is missing',
          _ => 'Can’t tell if signed in',
        };

  List<Widget> _status(RepositoryHost host) {
    final ws = context.ws;
    final fixes = _model.fixes;
    return [
      if (host.signedIn)
        Row(
          children: [
            Icon(LucideIcons.check, size: WsMetrics.iconMd, color: ws.success),
            const SizedBox(width: WsMetrics.space2),
            Text(_statusOf(host), style: compactStyle(ws.text)),
          ],
        )
      else
        WarningNotice(_notSignedIn(host)),
      if (host.problem case final problem?)
        WarningNotice('Can’t read ${host.name}: $problem', danger: true),
      if (fixes.isNotEmpty)
        Align(
          alignment: .centerStart,
          child: Segments<RepositoryFix>(
            options: fixes,
            selected: _model.fix!,
            onSelect: _model.chooseFix,
            wrap: true,
          ),
        ),
    ];
  }

  String _notSignedIn(RepositoryHost host) => switch (host.status?.state) {
    .signedOut =>
      'GitHub is not signed in on ${host.name}, so it can’t read repositories.',
    .cliMissing => 'Install the GitHub CLI (gh) on ${host.name}',
    _ => 'Can’t tell if GitHub is signed in on ${host.name}.',
  };

  List<Widget> _options() {
    if (!_model.loaded) return const [LoadingRow()];
    final heading = smallStyle(context.ws.textMuted, WsMetrics.fwSemibold);
    final searched = _model.query.trim().isNotEmpty;
    if (_model.projects.isEmpty && !searched) {
      return [
        Text('No GitHub repositories in your projects yet', style: heading),
        Text('Type owner/name to clone one.', style: _muted),
      ];
    }
    final projects = _model.visibleProjects;
    final typed = _model.typed;
    final found = _model.found;
    return [
      if (projects.isNotEmpty) Text('From your projects', style: heading),
      for (final project in projects)
        _option(
          project.key,
          '${project.repository.owner}/${project.repository.name}',
          'on ${project.hosts.map((host) => host.name).join(' and ')}',
        ),
      if (typed != null && !_model.hasProject(keyOf(typed))) ...[
        Text(
          'You don’t have ${typed.owner}/${typed.name}. Clone it to work on it here.',
          style: _muted,
        ),
        Text('Not in your projects', style: heading),
        if (_model.searching)
          const LoadingRow()
        else if (found?.repository case final repository?) ...[
          if (repositoryOf(repository.nameWithOwner) case final name?)
            _option(
              keyOf(name),
              repository.nameWithOwner,
              '${repository.renamed ? 'Renamed on GitHub · ' : ''}Clone to ${_model.cloneHost?.name ?? ''}',
            ),
        ] else if (found?.reason case final reason?)
          Text(_problemOf(reason, found?.detail), style: _muted),
      ],
      if (projects.isEmpty && typed == null && searched)
        Text('No results', style: _muted),
    ];
  }

  String _problemOf(ReadProblem reason, String? detail) {
    final name = _model.readThroughHost?.name ?? 'this host';
    return switch (reason) {
      .notFound || .noAccess =>
        'Not found or no access${detail == null ? '' : ' · $detail'}',
      .rateLimited => 'GitHub’s rate limit is reached. Try again later.',
      .signedOut => 'GitHub is not signed in on $name.',
      .cliMissing => 'Install the GitHub CLI (gh) on $name',
      .unreachable => 'Can’t reach $name.',
      .other => detail ?? 'GitHub could not look it up.',
    };
  }

  Widget _option(String key, String label, String detail) {
    _order.add(key);
    final added = _model.isAdded(key);
    final note = added ? 'Already added' : detail;
    final cloningNow = _model.cloning.contains(key);
    final failure = _model.failures[key];
    return _RepositoryOption(
      key: Key('repository $key'),
      focus: _nodeFor(key),
      label: label,
      note: note,
      spoken: [label, note, if (cloningNow) 'cloning', ?failure].join(', '),
      checked: !added && _model.checked.contains(key),
      disabled: added,
      busy: cloningNow,
      error: failure,
      onTap: added ? null : () => _model.toggle(key),
      onKey: (event) => _rowKey(key, event, () => _model.toggle(key)),
    );
  }

  Widget _folderRow() {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Row(
          children: [
            Text('Clone into', style: smallStyle(ws.textMuted)),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Text(
                _model.folder.isEmpty ? 'No folder yet' : _model.folder,
                key: const Key('clone folder'),
                maxLines: 1,
                overflow: .ellipsis,
                style: uiStyle(ws.text),
              ),
            ),
            GhostButton(
              label: 'Change…',
              onPressed: () => setState(() {
                _changingFolder = true;
                _folder.text = _model.folder;
              }),
            ),
          ],
        ),
        if (_changingFolder)
          TextField(
            key: const Key('clone folder field'),
            controller: _folder,
            onChanged: _model.setFolder,
            style: const TextStyle(fontSize: WsMetrics.fsCompact),
            decoration: const InputDecoration(isDense: true),
          ),
      ],
    );
  }
}

class const _RepositoryOption({
  super.key,
  required final FocusNode focus,
  required final String label,
  required final String note,
  required final String spoken,
  required final bool checked,
  required final bool disabled,
  required final bool busy,
  required final VoidCallback? onTap,
  required final KeyEventResult Function(KeyEvent event) onKey,
  final String? error,
}) extends StatelessWidget {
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
      onTap: onTap,
      child: ListenableBuilder(
        listenable: focus,
        builder: (context, _) => Focus(
          focusNode: focus,
          onKeyEvent: (_, event) => onKey(event),
          child: InkButton(
            onTap: onTap,
            child: Container(
              padding: const .symmetric(
                horizontal: WsMetrics.space2,
                vertical: WsMetrics.space2,
              ),
              decoration: roundedBox(focus.hasFocus ? ws.subtle : null),
              child: Row(
                crossAxisAlignment: .start,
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
                      crossAxisAlignment: .start,
                      children: [
                        OneLine(label, uiStyle(faint ? ws.textFaint : ws.text)),
                        OneLine(note, smallStyle(ws.textFaint)),
                        if (error case final error?)
                          Text(error, style: smallStyle(ws.danger)),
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
