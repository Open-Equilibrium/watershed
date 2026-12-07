import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/attachments.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'composer_attachments.dart';

/// The files the next message will send, above the composer's input (T3 Code's attachment strip).
class AttachmentStrip extends StatelessWidget {
  const AttachmentStrip({super.key, required this.attachments});

  final ComposerAttachments attachments;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: attachments,
    builder: (context, _) => attachments.items.isEmpty
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 64),
              child: SingleChildScrollView(
                child: Wrap(
                  spacing: WsMetrics.space3,
                  runSpacing: WsMetrics.space2,
                  children: [
                    for (final item in attachments.items)
                      _Chip(item: item, attachments: attachments),
                  ],
                ),
              ),
            ),
          ),
  );
}

class _Chip extends StatelessWidget {
  const _Chip({required this.item, required this.attachments});

  final ComposerAttachment item;
  final ComposerAttachments attachments;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted);
    return Container(
      padding: const EdgeInsets.only(
        left: WsMetrics.space3,
        right: WsMetrics.space2,
      ),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(
            item.kind == BridgeAttachmentKind.image
                ? LucideIcons.image
                : LucideIcons.file,
            size: 14,
            color: ws.textMuted,
          ),
          const SizedBox(width: WsMetrics.space2),
          Flexible(
            child: Text(
              item.name,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: ws.text),
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
          Text(formatBytes(item.size), style: muted),
          switch (item.state) {
            ComposerAttachmentState.uploading => Text(
              '  Uploading…',
              style: muted,
            ),
            ComposerAttachmentState.failed => Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  '  ${item.reason ?? 'Upload failed'}',
                  style: TextStyle(color: ws.danger),
                ),
                GhostButton(
                  label: 'Retry',
                  onPressed: () => attachments.retry(item.key),
                ),
              ],
            ),
            ComposerAttachmentState.ready => const SizedBox.shrink(),
          },
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Remove ${item.name}',
            onPressed: () => attachments.remove(item.key),
          ),
        ],
      ),
    );
  }
}
