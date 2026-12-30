import 'dart:async';

import 'package:flutter/material.dart';

import '../choice_dialog.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'session_menus.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart' show SourcePlatform;

typedef ProjectChoice = ({String? address, String? environment, String? root});

Future<void> pickProject(
  BuildContext context,
  SessionState state, {
  required void Function(ProjectChoice chosen) choose,
}) {
  final address = state.startAddress;
  final environment = state.environmentOf(address);
  void chose(String? root) =>
      choose((address: address, environment: environment, root: root));
  return showOwnedDialog<void>(
    context: context,
    barrierColor: context.ws.scrim,
    builder: (dialog) => _ProjectPicker(
      state: state,
      choose: (chosen) {
        if (chosen.add) {
          unawaited(addProjectFolder(state, chose));
        } else {
          chose(chosen.root);
        }
        Navigator.of(dialog).pop();
      },
    ),
  );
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

class const _ProjectPicker({
  required final SessionState state,
  required final void Function(({bool add, String? root}) chosen) choose,
}) extends StatefulWidget {
  @override
  State<_ProjectPicker> createState() => _ProjectPickerState();
}

class _ProjectPickerState() extends State<_ProjectPicker> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final typed = _query.trim().toLowerCase();
    final current = widget.state.startRoot.value;
    final found = [
      for (final root in widget.state.projects.roots.value)
        if (projectName(root).toLowerCase().contains(typed) ||
            root.toLowerCase().contains(typed))
          root,
    ];
    final count = found.length + 2;
    return choiceDialog(
      context,
      dialogKey: const Key('project picker'),
      empty: typed.isNotEmpty && found.isEmpty ? 'No results' : null,
      choices: ChoiceList(
        count: count,
        headings: {if (found.isNotEmpty) 1: 'Projects'},
        header: choiceSearch(
          context,
          fieldKey: const Key('project search'),
          hint: 'Search projects',
          onChanged: (text) => setState(() => _query = text),
        ),
        onChoose: (index) => widget.choose((
          add: index == count - 1,
          root: index == 0 || index == count - 1 ? null : found[index - 1],
        )),
        itemBuilder: (context, index) {
          if (index == 0) {
            return _Row(
              key: const Key('project no project'),
              icon: LucideIcons.folderOpen,
              label: 'No project',
              current: current == null,
            );
          }
          if (index == count - 1) {
            return _Row(
              key: const Key('project add'),
              icon: LucideIcons.plus,
              label: 'Add project…',
            );
          }
          final root = found[index - 1];
          Widget row(Widget? trailing) => _Row(
            key: Key('project $root'),
            icon: LucideIcons.folder,
            label: projectName(root),
            detail: root,
            current: root == current,
            trailing: trailing,
          );
          if (!widget.state.projects.canRemove(root)) {
            return row(null);
          }
          return RowMenu(
            actions: [
              RowAction(
                'Remove project',
                () => unawaited(
                  widget.state.removeProject(root).then((_) {
                    if (mounted) setState(() {});
                  }),
                ),
              ),
            ],
            builder: (context, menu, _) => row(menu),
          );
        },
      ),
    );
  }
}

class const _Row({
  super.key,
  required final IconData icon,
  required final String label,
  final String? detail,
  final bool current = false,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MergeSemantics(
      child: Semantics(
        label: label,
        button: true,
        selected: current,
        child: Container(
          height: WsMetrics.rowMenu,
          padding: const .symmetric(horizontal: WsMetrics.space2),
          child: Row(
            children: [
              Icon(icon, size: WsMetrics.iconMd, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: uiStyle(ws.text),
                ),
              ),
              if (detail case final detail?) ...[
                const SizedBox(width: WsMetrics.space3),
                Flexible(
                  child: Text(
                    detail,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: smallStyle(ws.textFaint),
                  ),
                ),
              ],
              if (current)
                Icon(
                  LucideIcons.check,
                  size: WsMetrics.iconSm,
                  color: ws.textMuted,
                ),
              ?trailing,
            ],
          ),
        ),
      ),
    );
  }
}
