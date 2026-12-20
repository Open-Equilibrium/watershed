import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/source.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import 'repository_add_model.dart';
import 'workspace_state.dart';

Future<void> changeRepositoryOf(
  BuildContext context, {
  required SessionState sessions,
  required WorkspaceState workspace,
  required OpenPage open,
}) async {
  final model = RepositoryAddModel(
    sessions: sessions,
    workspace: workspace,
    area: open.area,
    source: open.source,
  );
  unawaited(model.load());
  final repository = await showDialog<BridgeSourceRepository>(
    context: context,
    builder: (_) => _ChangeRepositoryDialog(model: model),
  );
  final source = open.source!;
  if (repository != null &&
      await workspace.changeRepository(source, repository)) {
    final current =
        await workspace.workspace.readThrough(sourceId: source) ??
        sessions.environmentOf(sessions.viewAddress);
    final host = model.readThroughFor(repository, current);
    if (host != null && host != current) {
      await workspace.setReadThrough(source, host);
    }
  }
  model.dispose();
}

typedef CheckoutHost = ({String environment, String name});

Future<List<CheckoutHost>> checkoutHostsOf(
  SessionState sessions,
  BridgeSourceRepository repository,
) async {
  final wanted = keyOf(repository);
  Future<CheckoutHost?> holding(String? address) async {
    final environment = sessions.environmentOf(address);
    if (environment == null) return null;
    try {
      final projects = await sessions.gitProjectsOf(address);
      final holds = projects.any(
        (project) => switch (githubRemoteOf(project.remoteUrl)) {
          final remote? => keyOf(remote) == wanted,
          null => false,
        },
      );
      return holds
          ? (environment: environment, name: sessions.hostNameOf(address))
          : null;
    } on Object {
      return null;
    }
  }

  final found = await Future.wait([
    for (final address in sessions.hostAddresses)
      if (sessions.answers(address)) holding(address),
  ]);
  return [for (final host in found) ?host];
}

Future<void> removeRepositorySource(
  BuildContext context,
  WorkspaceState workspace,
  OpenPage open,
) async {
  final source = workspace
      .sources(open.area)
      .value
      .where((source) => source.id == open.source)
      .firstOrNull;
  if (source == null) return;
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => DangerDialog(
      title: 'Remove the Source “${source.name}”?',
      action: 'Remove Source',
      children: [
        Text(
          'Its View tabs go, and Liquid stops showing its rows. Nothing on '
          'GitHub changes.',
          style: DangerDialog.text(context),
        ),
      ],
    ),
  );
  if (confirmed == true) await workspace.removeSource(source.id);
}

class _ChangeRepositoryDialog extends StatefulWidget {
  const _ChangeRepositoryDialog({required this.model});

  final RepositoryAddModel model;

  @override
  State<_ChangeRepositoryDialog> createState() =>
      _ChangeRepositoryDialogState();
}

class _ChangeRepositoryDialogState extends State<_ChangeRepositoryDialog> {
  final _query = TextEditingController();

  @override
  void initState() {
    super.initState();
    widget.model.addListener(_changed);
  }

  @override
  void dispose() {
    widget.model.removeListener(_changed);
    _query.dispose();
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  BridgeSourceRepository? get _chosen {
    final model = widget.model;
    final found = model.found?.repository;
    final name = found == null ? null : repositoryOf(found.nameWithOwner);
    final typed = model.typed;
    return name ??
        (typed != null && model.hasProject(keyOf(typed)) ? typed : null);
  }

  @override
  Widget build(BuildContext context) {
    final model = widget.model;
    final chosen = _chosen;
    final added = chosen != null && model.isAdded(keyOf(chosen));
    return ActionDialog(
      title: 'Change the repository',
      actions: [
        GhostButton(
          label: 'Cancel',
          onPressed: () => Navigator.of(context).pop(),
        ),
        PrimaryButton(
          label: 'Change repository',
          onPressed: chosen == null || added
              ? null
              : () => Navigator.of(context).pop(chosen),
          disabledReason: added
              ? 'Already added'
              : 'Look up or pick a repository first',
        ),
      ],
      children: [
        TextField(
          controller: _query,
          autofocus: true,
          onChanged: model.setQuery,
          decoration: const InputDecoration(
            labelText: 'Repository',
            hintText: 'owner/name',
          ),
        ),
        if (model.searching)
          Text('Looking up…', style: TextStyle(color: context.ws.textMuted))
        else if (model.lookupShown && chosen == null)
          Text(
            'Not found or no access',
            style: TextStyle(color: context.ws.textMuted),
          ),
        if (chosen case final picked?) Text('${picked.owner}/${picked.name}'),
        if (added)
          Text('Already added', style: TextStyle(color: context.ws.textMuted)),
      ],
    );
  }
}
