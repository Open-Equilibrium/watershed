import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../search_menu.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../workspace/workspace_state.dart' show SourcePlatform;
import 'session_menus.dart';

typedef ProjectChoice = ({String? address, String? environment, String? root});

Future<void> pickProject(
  BuildContext context,
  SessionState state, {
  required void Function(ProjectChoice chosen) choose,
}) async {
  final address = state.startAddress;
  final environment = state.environmentOf(address);
  List<String>? remote;
  if (address != null) {
    final projects = await state.attempt(
      () => state.liveHost(address, environment).taskProjects(),
      'list projects on ${state.hostNameOf(address)}',
    );
    if (!context.mounted || projects == null || state.startAddress != address) {
      return;
    }
    remote = [for (final project in projects) project.root];
  }
  bool removable(String root) =>
      address == null && state.projects.canRemove(root);
  void chose(String? root) {
    if (state.startAddress == address) {
      choose(
        root == null
            ? (
                address: null,
                environment: state.environmentOf(null),
                root: null,
              )
            : (address: address, environment: environment, root: root),
      );
    }
  }

  final run = await searchDialog<VoidCallback>(context, (choose) {
    final current = state.startRoot.value;
    MenuRow row(String root) => .custom(
      key: Key('project $root'),
      label: projectName(root),
      leading: SmallIcon(LucideIcons.folder, context.ws.textFaint),
      checked: root == current,
      onTap: () => choose(() => chose(root)),
      child: RowMenu(
        actions: [
          if (removable(root))
            RowAction(
              'Remove project',
              () => unawaited(state.removeProject(root)),
            ),
        ],
        builder: (context, menu, _) => Row(
          children: [
            Expanded(child: MenuLabel(projectName(root), detail: root)),
            if (removable(root)) menu,
          ],
        ),
      ),
    );
    return ListenableBuilder(
      listenable: state.projects.roots,
      builder: (context, _) => SearchMenu(
        key: const Key('project picker'),
        searchKey: const Key('project search'),
        hint: 'Search projects',
        find: (typed) {
          final words = searchWords(typed);
          return Found(
            [
              for (final root in remote ?? state.projects.roots.value)
                if (holdsWords('${projectName(root)} $root', words)) row(root),
            ],
            heading: 'Projects',
            first: [
              MenuRow(
                key: const Key('project no project'),
                icon: LucideIcons.folderOpen,
                label: 'No project',
                checked: current == null,
                onTap: () => choose(() => chose(null)),
              ),
            ],
            last: [
              if (address == null)
                MenuRow(
                  key: const Key('project add'),
                  icon: LucideIcons.plus,
                  label: 'Add project…',
                  onTap: () =>
                      choose(() => unawaited(addProjectFolder(state, chose))),
                ),
            ],
          );
        },
      ),
    );
  });
  run?.call();
}

Future<void> addProjectFolder(
  SessionState state,
  void Function(String? root) choose,
) async {
  final root = await pickProjectFolder(state);
  if (root != null) choose(root);
}

Future<String?> pickProjectFolder(SessionState state) async {
  final root = await SourcePlatform.pickFolder();
  if (root != null) await state.addProject(root);
  return root;
}
