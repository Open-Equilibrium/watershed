import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/handoff.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _noProject = '';

Future<void> moveThreadToProject(
  BuildContext context,
  SessionState state,
  HostThread listed,
) async {
  final projects = state
      .hostProjectsOf(listed.address)
      .then(
        (read) => [
          for (final project in read)
            if (project.root != listed.root &&
                !state.isNoProjectRoot(project.root))
              project,
        ],
        onError: (Object error) {
          state.notify(
            NoticeLevel.error,
            'Could not read the projects. $error',
          );
          return const <BridgeHostProject>[];
        },
      );
  final target = await showDialog<String>(
    context: context,
    builder: (context) => _MoveThreadDialog(
      current: listed.thread.worktree ?? listed.root,
      inProject: !state.isNoProject(listed),
      projects: projects,
    ),
  );
  if (target == null) return;
  await state.moveThread(
    address: listed.address,
    root: listed.root,
    id: listed.thread.id,
    target: target == _noProject ? null : target,
  );
}

class _MoveThreadDialog extends StatefulWidget {
  const _MoveThreadDialog({
    required this.current,
    required this.inProject,
    required this.projects,
  });

  final String current;
  final bool inProject;
  final Future<List<BridgeHostProject>> projects;

  @override
  State<_MoveThreadDialog> createState() => _MoveThreadDialogState();
}

class _MoveThreadDialogState extends State<_MoveThreadDialog> {
  final _search = TextEditingController();
  List<BridgeHostProject>? _projects;
  String? _picked;

  @override
  void initState() {
    super.initState();
    unawaited(
      widget.projects.then((read) {
        if (mounted) setState(() => _projects = read);
      }),
    );
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    final needle = _search.text.trim().toLowerCase();
    final projects = _projects;
    final shown = [
      for (final project in projects ?? const <BridgeHostProject>[])
        if (needle.isEmpty ||
            project.title.toLowerCase().contains(needle) ||
            project.root.toLowerCase().contains(needle))
          project,
    ];
    Widget option(String value, String title, String? detail) {
      final picked = _picked == value;
      return Shortcuts(
        shortcuts: activateKeys,
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            onTap: () => setState(() => _picked = value),
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            child: Container(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space2,
              ),
              decoration: BoxDecoration(
                color: picked ? ws.selected : null,
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              ),
              child: Row(
                spacing: WsMetrics.space3,
                children: [
                  Icon(LucideIcons.folder, size: 16, color: ws.textMuted),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(title, style: TextStyle(color: ws.text)),
                        if (detail != null)
                          Text(
                            detail,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: ws.textFaint,
                              fontSize: WsMetrics.fsSmall,
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (picked)
                    Icon(LucideIcons.check, size: 16, color: ws.accent),
                ],
              ),
            ),
          ),
        ),
      );
    }

    final picked = _picked;
    return ActionDialog(
      title: 'Move thread to project',
      actions: [
        PrimaryButton(
          label: 'Move thread',
          disabledReason: 'Choose a project first.',
          onPressed: picked == null
              ? null
              : () => Navigator.of(context).pop(picked),
        ),
      ],
      children: [
        Text(
          'The conversation stays with the thread. Files stay in their '
          'current folder.',
          style: muted,
        ),
        Text('Current folder', style: muted),
        Text(widget.current, style: monoStyle(context)),
        TextField(
          key: const Key('move project search'),
          controller: _search,
          onChanged: (_) => setState(() => _picked = null),
          decoration: const InputDecoration(
            hintText: 'Search projects',
            isDense: true,
          ),
        ),
        Semantics(
          label: 'Destination project',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (projects == null)
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  child: Text('Loading…', style: muted),
                )
              else if (shown.isEmpty && needle.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  child: Text('No matching projects.', style: muted),
                ),
              for (final project in shown)
                option(project.root, project.title, project.root),
              if (widget.inProject) option(_noProject, 'No project', null),
            ],
          ),
        ),
      ],
    );
  }
}
