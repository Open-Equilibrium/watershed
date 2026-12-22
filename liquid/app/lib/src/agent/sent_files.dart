import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/attachments.dart';
import '../rust/api/files.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_preview.dart';
import 'host_picture.dart';
import 'image_viewer.dart';
import 'media_tile.dart';

const _pictureHeight = 192.0;
const _tile = Size(160, 120);
const _cardWidth = 256.0;
const _foldAt = 4;
const _previewBytes = 128 * 1024;

String _startOf(Uint8List bytes) {
  if (bytes.length <= _previewBytes) return utf8.decode(bytes);
  var end = _previewBytes;
  while (end > _previewBytes - 4 && bytes[end] & 0xC0 == 0x80) {
    end--;
  }
  return utf8.decode(Uint8List.sublistView(bytes, 0, end));
}

class SentFiles extends StatefulWidget {
  const SentFiles({super.key, required this.state, required this.files});

  final SessionState state;
  final List<BridgeAttachment> files;

  @override
  State<SentFiles> createState() => _SentFilesState();
}

class _SentFilesState extends State<SentFiles> {
  var _all = false;

  Widget _media(BridgeAttachment file, String type) {
    final thread = widget.state.thread;
    return MediaTile(
      key: ValueKey(file.id),
      name: file.shown,
      type: type,
      load: () async => (await thread.session!.attachmentMedia(file)).bytes,
      onDownload: () => unawaited(thread.downloadSent(file)),
    );
  }

  @override
  Widget build(BuildContext context) {
    final pictures = [
      for (final file in widget.files)
        if (file.kind == BridgeAttachmentKind.image) file,
    ];
    final media = <Widget>[];
    final files = <BridgeAttachment>[];
    for (final file in widget.files) {
      if (file.kind == BridgeAttachmentKind.image) continue;
      final type = widget.state.thread.readOnly
          ? null
          : playableType(file.name, file.mimeType);
      if (type == null) {
        files.add(file);
      } else {
        media.add(_media(file, type));
      }
    }
    final folds = files.length > _foldAt;
    final shown = folds && !_all ? files.take(_foldAt - 1).toList() : files;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      spacing: WsMetrics.space1,
      children: [
        if (pictures.length == 1)
          SentPicture(widget.state, pictures, 0, height: _pictureHeight)
        else if (pictures.isNotEmpty)
          Wrap(
            alignment: WrapAlignment.end,
            spacing: WsMetrics.space1,
            runSpacing: WsMetrics.space1,
            children: [
              for (var index = 0; index < pictures.length; index++)
                SentPicture(
                  widget.state,
                  pictures,
                  index,
                  width: _tile.width,
                  height: _tile.height,
                  fit: BoxFit.cover,
                ),
            ],
          ),
        ...media,
        for (final file in shown) _FileCard(state: widget.state, file: file),
        if (folds)
          GhostButton(
            label: _all
                ? 'Show less'
                : 'Show ${files.length - shown.length} more',
            onPressed: () => setState(() => _all = !_all),
          ),
      ],
    );
  }
}

class SentPicture extends StatelessWidget {
  const SentPicture(
    this.state,
    this.pictures,
    this.index, {
    super.key,
    this.width,
    this.height,
    this.fit = BoxFit.contain,
  });

  final SessionState state;
  final List<BridgeAttachment> pictures;
  final int index;
  final double? width;
  final double? height;
  final BoxFit fit;

  @override
  Widget build(BuildContext context) {
    final thread = state.thread;
    final session = thread.session;
    HostPicture picture(SessionBackend session, BridgeAttachment file) =>
        HostPicture(
          session,
          file.id,
          (session) => session.attachmentMedia(file),
        );
    final file = pictures[index];
    return PictureView(
      name: file.shown,
      width: width,
      height: height,
      fit: fit,
      picture: session == null ? null : picture(session, file),
      onOpen: () => unawaited(
        showImageViewer(
          context,
          index: index,
          images: () => [
            for (final each in pictures)
              (
                name: each.shown,
                picture: picture(session!, each),
                onDraw: null,
                onDownload: () => unawaited(thread.downloadSent(each)),
              ),
          ],
        ),
      ),
    );
  }
}

class _FileCard extends StatelessWidget {
  const _FileCard({required this.state, required this.file});

  final SessionState state;
  final BridgeAttachment file;

  void _preview(BuildContext context) {
    final session = state.thread.session;
    if (session == null) return;
    unawaited(
      showDialog<void>(
        context: context,
        builder: (context) => PreviewDialog(
          name: file.shown,
          actions: [_download()],
          child: _FilePreview(asset: session.attachmentMedia(file)),
        ),
      ),
    );
  }

  Widget _download() => LiquidIconButton(
    icon: LucideIcons.download,
    tooltip: 'Download ${file.shown}',
    onPressed: () => unawaited(state.thread.downloadSent(file)),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final dot = file.shown.lastIndexOf('.');
    final extension = dot > 0
        ? file.shown.substring(dot + 1).toUpperCase()
        : 'File';
    return Container(
      width: _cardWidth,
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: roundedBox(ws.hover),
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              button: !state.thread.readOnly,
              label: state.thread.readOnly
                  ? file.shown
                  : 'Preview ${file.shown}',
              excludeSemantics: true,
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                onTap: state.thread.readOnly ? null : () => _preview(context),
                child: Row(
                  spacing: WsMetrics.space3,
                  children: [
                    Icon(LucideIcons.file, size: 20, color: ws.textMuted),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            file.shown,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: compactStyle(ws.text, WsMetrics.fwMedium),
                          ),
                          Text(
                            '$extension · '
                            '${formatBytes(file.sizeBytes.toInt())}',
                            style: smallStyle(ws.textMuted),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (!state.thread.readOnly) _download(),
        ],
      ),
    );
  }
}

class _FilePreview extends StatelessWidget {
  const _FilePreview({required this.asset});

  final Future<BridgeFileAsset> asset;

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: asset,
    builder: (context, snapshot) {
      if (snapshot.hasError) return unavailableFilePreview(context);
      final file = snapshot.data;
      if (file == null) return const Center(child: LoadingRow());
      if (file.mimeType == 'application/pdf') {
        return PdfPreview(bytes: file.bytes);
      }
      final String text;
      try {
        text = _startOf(file.bytes);
      } on FormatException {
        return const Center(child: Text('No preview for this file'));
      }
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          Flexible(
            child: SingleChildScrollView(
              child: SelectableText(text, style: monoStyle(context)),
            ),
          ),
          if (file.bytes.length > _previewBytes)
            Text(
              'The first ${formatBytes(_previewBytes)} of '
              '${formatBytes(file.bytes.length)}. '
              'Download the file for the rest.',
              style: smallStyle(context.ws.textMuted),
            ),
        ],
      );
    },
  );
}
