import 'package:flutter/material.dart';

import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/table_pickers.dart' show ChoiceList;
import '../workspace/workspace_state.dart' show SourcePlatform;

Future<bool> pickProject(BuildContext context, SessionState state) async {
  final chosen = await showDialog<({bool add, String? root})>(
    context: context,
    builder: (_) => _ProjectPicker(state: state),
  );
  if (chosen == null || !context.mounted) return false;
  var root = chosen.root;
  if (chosen.add) {
    root = await SourcePlatform.pickFolder();
    if (root == null) return false;
    await state.addProject(root);
  }
  state.chooseStartRoot(root);
  return true;
}

class _ProjectPicker extends StatefulWidget {
  const _ProjectPicker({required this.state});

  final SessionState state;

  @override
  State<_ProjectPicker> createState() => _ProjectPickerState();
}

class _ProjectPickerState extends State<_ProjectPicker> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final typed = _query.trim().toLowerCase();
    final current = widget.state.startRoot.value;
    final found = [
      for (final root in widget.state.projects.roots.value)
        if (projectName(root).toLowerCase().contains(typed) ||
            root.toLowerCase().contains(typed))
          root,
    ];
    final count = found.length + 2;
    return CallbackShortcuts(
      bindings: {escapeKey: () => Navigator.of(context).pop()},
      child: Dialog(
        key: const Key('project picker'),
        backgroundColor: ws.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    child: ChoiceList(
                      count: count,
                      headings: {if (found.isNotEmpty) 1: 'Projects'},
                      header: Padding(
                        padding: const EdgeInsets.only(
                          bottom: WsMetrics.space2,
                        ),
                        child: TextField(
                          key: const Key('project search'),
                          autofocus: true,
                          onChanged: (text) => setState(() => _query = text),
                          style: const TextStyle(fontSize: WsMetrics.fsCompact),
                          decoration: InputDecoration(
                            isDense: true,
                            hintText: 'Search projects',
                            prefixIcon: Icon(
                              LucideIcons.search,
                              size: 14,
                              color: ws.textFaint,
                            ),
                            prefixIconConstraints: const BoxConstraints(
                              minWidth: 28,
                            ),
                            border: OutlineInputBorder(
                              borderRadius: BorderRadius.circular(
                                WsMetrics.radiusMd,
                              ),
                            ),
                          ),
                        ),
                      ),
                      onChoose: (index) => Navigator.of(context).pop((
                        add: index == count - 1,
                        root: index == 0 || index == count - 1
                            ? null
                            : found[index - 1],
                      )),
                      itemBuilder: (context, index, chosen) {
                        if (index == 0) {
                          return _Row(
                            key: const Key('project no project'),
                            icon: LucideIcons.folderOpen,
                            label: 'No project',
                            current: current == null,
                            chosen: chosen,
                          );
                        }
                        if (index == count - 1) {
                          return _Row(
                            key: const Key('project add'),
                            icon: LucideIcons.plus,
                            label: 'Add project…',
                            chosen: chosen,
                          );
                        }
                        final root = found[index - 1];
                        return _Row(
                          key: Key('project $root'),
                          icon: LucideIcons.folder,
                          label: projectName(root),
                          detail: root,
                          current: root == current,
                          chosen: chosen,
                        );
                      },
                    ),
                  ),
                ),
                if (typed.isNotEmpty && found.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(WsMetrics.space2),
                    child: Text(
                      'No results',
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _Row extends StatelessWidget {
  const _Row({
    super.key,
    required this.icon,
    required this.label,
    required this.chosen,
    this.detail,
    this.current = false,
  });

  final IconData icon;
  final String label;
  final String? detail;
  final bool chosen;
  final bool current;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MergeSemantics(
      child: Semantics(
        label: label,
        button: true,
        selected: chosen,
        child: Container(
          height: 28,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Row(
            children: [
              Icon(icon, size: 16, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
                ),
              ),
              if (detail case final detail?) ...[
                const SizedBox(width: WsMetrics.space3),
                Flexible(
                  child: Text(
                    detail,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      color: ws.textFaint,
                    ),
                  ),
                ),
              ],
              if (current)
                Icon(LucideIcons.check, size: 14, color: ws.textMuted),
            ],
          ),
        ),
      ),
    );
  }
}
