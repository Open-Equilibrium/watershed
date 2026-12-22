import 'dart:async';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import 'workspace_state.dart';

class MarkdownDrop extends StatelessWidget {
  const MarkdownDrop({
    super.key,
    required this.state,
    required this.area,
    required this.onOver,
    this.parent,
    this.here,
    this.enabled = true,
    required this.child,
  });

  final WorkspaceState state;
  final String area;
  final String? parent;
  final bool Function()? here;
  final ValueChanged<bool> onOver;
  final bool enabled;
  final Widget child;

  static bool _imports(DropItem item) =>
      item is DropItemDirectory ||
      const ['.md', '.markdown'].any(item.path.toLowerCase().endsWith);

  void _dropped(DropDoneDetails details) {
    final paths = [
      for (final item in details.files)
        if (_imports(item)) item.path,
    ];
    if (paths.length < details.files.length) {
      state.inform(
        'Only Markdown files and folders of them become Pages here.',
      );
    }
    if (paths.isEmpty) return;
    unawaited(
      state.importMarkdown(area, parent: parent, paths: paths, here: here),
    );
  }

  @override
  Widget build(BuildContext context) => DropTarget(
    enable: enabled,
    onDragEntered: (_) => onOver(true),
    onDragExited: (_) => onOver(false),
    onDragDone: (details) {
      onOver(false);
      _dropped(details);
    },
    child: child,
  );
}
