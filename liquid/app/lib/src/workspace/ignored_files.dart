import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../reveal_file.dart';
import '../rust/api/source.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'source_kind.dart';
import 'workspace_state.dart';

void showIgnored(
  BuildContext context,
  WorkspaceState state,
  String source,
  String inside,
  List<BridgeFileEntry> ignored,
) {
  Future<void> reveal() async {
    final root = await state.workspace.sourcePath(sourceId: source);
    if (root == null) return;
    final folder = inside.isEmpty ? root : '$root/$inside';
    await state.told(revealFile('$folder/${ignored.first.name}'));
  }

  unawaited(
    showDialog<void>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'Ignored by .gitignore',
        width: 360,
        dismiss: 'Close',
        actions: [
          SecondaryButton(
            label: revealLabel,
            onPressed: () => unawaited(reveal()),
          ),
        ],
        children: [
          SizedBox(
            height: (ignored.length * WsMetrics.rowSide).clamp(0, 240),
            child: ListView.builder(
              itemExtent: WsMetrics.rowSide,
              itemCount: ignored.length,
              itemBuilder: (context, at) => Row(
                spacing: WsMetrics.space2,
                children: [
                  Icon(
                    sourceIcon(ignored[at].name, folder: ignored[at].folder),
                    size: WsMetrics.iconSm,
                    color: context.ws.textFaint,
                  ),
                  Expanded(child: OneLine(ignored[at].name, null)),
                ],
              ),
            ),
          ),
          Text(
            'Liquid does not show, read or index these files.',
            style: compactStyle(context.ws.textMuted),
          ),
        ],
      ),
    ),
  );
}
