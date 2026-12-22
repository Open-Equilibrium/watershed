import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'composer_attachments.dart';
import 'image_viewer.dart';
import 'media_tile.dart';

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
  static const _thumbnail = 24.0;

  final ComposerAttachments attachments;

  void _view(BuildContext context) {
    final images = [
      for (final each in attachments.items)
        if (each.image) each.key,
    ];
    unawaited(
      showImageViewer(
        context,
        changes: attachments,
        index: images.indexOf(item.key),
        images: () => [
          for (final each in attachments.items)
            if (attachments.imageOf(each) case final bytes?)
              (
                name: each.name,
                picture: MemoryImage(bytes),
                onDraw: each.state == ComposerAttachmentState.ready
                    ? (name, png) => attachments.redraw(each.key, name, png)
                    : null,
                onDownload: null,
              ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted);
    return Container(
      padding: const EdgeInsets.only(
        left: WsMetrics.space3,
        right: WsMetrics.space2,
      ),
      decoration: roundedBox(ws.subtle),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (attachments.imageOf(item) case final bytes?)
            Tooltip(
              message: 'Preview ${item.name}',
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                onTap: () => _view(context),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                  child: Image.memory(
                    bytes,
                    width: _thumbnail,
                    height: _thumbnail,
                    cacheWidth: 2 * _thumbnail.toInt(),
                    fit: BoxFit.cover,
                    gaplessPlayback: true,
                    errorBuilder: (_, _, _) =>
                        Icon(LucideIcons.image, size: 14, color: ws.textMuted),
                  ),
                ),
              ),
            )
          else if (playableType(item.name, item.mimeType) case final type?)
            LiquidIconButton(
              icon: LucideIcons.play,
              tooltip: 'Play ${item.name}',
              onPressed: () => unawaited(
                showMedia(
                  context,
                  name: item.name,
                  type: type,
                  load: () => attachments.contentOf(item.key),
                ),
              ),
            )
          else
            Icon(LucideIcons.file, size: 14, color: ws.textMuted),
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
