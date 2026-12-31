import 'dart:async';

import 'package:flutter/material.dart';

import '../dialog_form.dart';
import '../menu.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../search_menu.dart';
import '../session/session_state.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/icons.dart';
import '../theme/theme.dart';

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
          state.notify(.error, 'Could not read the projects. $error');
          return const <HostProject>[];
        },
      );
  List<HostProject>? read;
  String? picked;
  Found find(FormDialogState form, String typed) {
    final known = read;
    if (known == null) {
      return .later(() async {
        read = await projects;
        return find(form, typed);
      });
    }
    MenuRow row(String value, String title, String? detail) => MenuRow(
      icon: LucideIcons.folder,
      label: title,
      detail: detail,
      checked: picked == value,
      onTap: () {
        picked = value;
        form.changed();
      },
    );
    final words = searchWords(typed);
    return Found(
      [
        for (final project in known)
          if (project.root == picked ||
              holdsWords('${project.title} ${project.root}', words))
            row(project.root, project.title, project.root),
      ],
      last: [
        if (!state.isNoProject(listed)) row(_noProject, 'No project', null),
      ],
    );
  }

  final target = await askForm<String>(
    context,
    FormDialog(
      title: 'Move thread to project',
      action: 'Move thread',
      missing: () => picked == null ? 'Choose a project first.' : null,
      send: () async => picked!,
      children: (context, form) {
        final muted = compactStyle(context.ws.textMuted);
        return [
          Text(
            'The conversation stays with the thread. Files stay in their '
            'current folder.',
            style: muted,
          ),
          Text('Current folder', style: muted),
          Text(
            listed.thread.worktree ?? listed.root,
            style: monoStyle(context),
          ),
          Semantics(
            label: 'Destination project',
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 360),
              child: SearchMenu(
                searchKey: const Key('move project search'),
                hint: 'Search projects',
                empty: 'No other projects yet',
                find: (typed) => find(form, typed),
              ),
            ),
          ),
        ];
      },
    ),
  );
  if (target == null) return;
  await state.moveThread(listed, target == _noProject ? null : target);
}
