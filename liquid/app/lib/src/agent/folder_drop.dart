import 'dart:async';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class FolderDrop extends StatefulWidget {
  const FolderDrop({
    super.key,
    required this.state,
    required this.onShow,
    required this.child,
  });

  final SessionState state;
  final VoidCallback onShow;
  final Widget child;

  @override
  State<FolderDrop> createState() => _FolderDropState();
}

class _FolderDropState extends State<FolderDrop> {
  var _over = false;

  Future<void> _dropped(DropDoneDetails details) async {
    final state = widget.state;
    final folders = [
      for (final file in details.files)
        if (FileSystemEntity.isDirectorySync(file.path)) file.path,
    ];
    if (folders.isEmpty && details.files.isNotEmpty) {
      state.notify(
        NoticeLevel.info,
        'Only folders can be added as projects. '
        'Drop files on the message field to attach them.',
      );
    }
    String? last;
    for (final folder in folders) {
      try {
        await state.addFolder(folder);
        last = folder;
      } on Object catch (error) {
        state.notify(
          NoticeLevel.error,
          'Could not add "${projectName(folder)}": $error',
        );
      }
    }
    if (last == null || !mounted) return;
    state.newSession(start: (address: null, root: last));
    widget.onShow();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return DropTarget(
      onDragEntered: (_) => setState(() => _over = true),
      onDragExited: (_) => setState(() => _over = false),
      onDragDone: (details) {
        setState(() => _over = false);
        unawaited(_dropped(details));
      },
      child: Stack(
        fit: StackFit.expand,
        children: [
          widget.child,
          if (_over)
            IgnorePointer(
              child: Container(
                margin: const EdgeInsets.all(WsMetrics.space2),
                decoration: roundedBox(ws.card, border: ws.accent),
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  spacing: WsMetrics.space3,
                  children: [
                    Icon(
                      LucideIcons.folderPlus,
                      size: WsMetrics.iconMd,
                      color: ws.textMuted,
                    ),
                    const Text(
                      'Drop folders to add projects',
                      textAlign: TextAlign.center,
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
