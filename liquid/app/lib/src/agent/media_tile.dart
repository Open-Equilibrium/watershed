import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_picture.dart';
import 'media_page.dart';

const _soundHeight = 102.0;
const _tile = Size(160, 120);

String? playableType(String name, [String mimeType = '']) {
  final type = mediaPageType(name) ?? knownMediaType(mimeType);
  return type == null || type.startsWith('font/') ? null : type;
}

String mediaUnavailable(String type) =>
    type.startsWith('audio/') ? 'Audio unavailable' : 'Video unavailable';

typedef LoadMedia = Future<Uint8List> Function();

Future<void> showMedia(
  BuildContext context, {
  required String name,
  required String type,
  required LoadMedia load,
  List<Widget> actions = const [],
}) => showDialog<void>(
  context: context,
  builder: (context) => PreviewDialog(
    name: name,
    actions: actions,
    child: _MediaPlayer(name: name, type: type, load: load),
  ),
);

class const _MediaPlayer({
  required final String name,
  required final String type,
  required final LoadMedia load,
}) extends StatefulWidget {
  @override
  State<_MediaPlayer> createState() => _MediaPlayerState();
}

class _MediaPlayerState() extends State<_MediaPlayer> {
  late var _bytes = widget.load();

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _bytes,
    builder: (context, loaded) {
      if (loaded.connectionState != .done) {
        return const Center(child: LoadingRow());
      }
      final bytes = loaded.data;
      if (bytes == null) {
        return Center(
          child: Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space2,
            children: [
              Text(
                mediaUnavailable(widget.type),
                style: smallStyle(context.ws.textMuted),
              ),
              GhostButton(
                label: 'Retry',
                onPressed: () => setState(() {
                  _bytes = widget.load();
                }),
              ),
            ],
          ),
        );
      }
      return MediaPage(name: widget.name, type: widget.type, bytes: bytes);
    },
  );
}

class const MediaTile({
  super.key,
  required final String name,
  required final String type,
  required final LoadMedia load,
  required final VoidCallback onDownload,
}) extends StatefulWidget {
  @override
  State<MediaTile> createState() => _MediaTileState();
}

class _MediaTileState() extends State<MediaTile> {
  var _playing = false;

  bool get _sound => widget.type.startsWith('audio/');

  Widget get _download => LiquidIconButton(
    icon: LucideIcons.download,
    tooltip: 'Download ${widget.name}',
    onPressed: widget.onDownload,
  );

  void _play() {
    if (_sound) return setState(() => _playing = true);
    unawaited(
      showMedia(
        context,
        name: widget.name,
        type: widget.type,
        load: widget.load,
        actions: [_download],
      ),
    );
  }

  Widget _button({required Widget child}) => Semantics(
    button: true,
    label: 'Play ${widget.name}',
    excludeSemantics: true,
    child: InkWell(
      borderRadius: .circular(WsMetrics.radius),
      onTap: _play,
      child: child,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = Text(
      widget.name,
      maxLines: 1,
      overflow: .ellipsis,
      style: compactStyle(ws.text),
    );
    if (!_sound) {
      return SizedBox.fromSize(
        size: _tile,
        child: DecoratedBox(
          decoration: roundedBox(ws.hover),
          child: _button(
            child: Padding(
              padding: const .all(WsMetrics.space2),
              child: Column(
                children: [
                  Expanded(
                    child: Icon(
                      LucideIcons.play,
                      size: 24,
                      color: ws.textMuted,
                    ),
                  ),
                  name,
                ],
              ),
            ),
          ),
        ),
      );
    }
    return Container(
      constraints: const BoxConstraints(maxWidth: 576),
      decoration: roundedBox(ws.hover),
      child: Column(
        mainAxisSize: .min,
        children: [
          Row(
            mainAxisSize: .min,
            children: [
              Flexible(
                child: _playing
                    ? Padding(
                        padding: const .all(WsMetrics.space2),
                        child: name,
                      )
                    : _button(
                        child: Padding(
                          padding: const .all(WsMetrics.space2),
                          child: Row(
                            mainAxisSize: .min,
                            spacing: WsMetrics.space2,
                            children: [
                              Icon(
                                LucideIcons.play,
                                size: WsMetrics.iconMd,
                                color: ws.textMuted,
                              ),
                              Flexible(child: name),
                            ],
                          ),
                        ),
                      ),
              ),
              _download,
            ],
          ),
          if (_playing)
            SizedBox(
              height: _soundHeight,
              child: _MediaPlayer(
                name: widget.name,
                type: widget.type,
                load: widget.load,
              ),
            ),
        ],
      ),
    );
  }
}
