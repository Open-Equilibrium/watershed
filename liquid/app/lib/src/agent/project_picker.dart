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
  void chose(String? root) =>
      choose((address: address, environment: environment, root: root));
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
          if (state.projects.canRemove(root))
            RowAction(
              'Remove project',
              () => unawaited(state.removeProject(root)),
            ),
        ],
        builder: (context, menu, _) => Row(
          children: [
            Expanded(child: MenuLabel(projectName(root), detail: root)),
            if (state.projects.canRemove(root)) menu,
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
              for (final root in state.projects.roots.value)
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
