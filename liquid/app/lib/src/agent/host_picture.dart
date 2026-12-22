import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/files.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

final _scheme = RegExp('^([a-zA-Z][a-zA-Z0-9+.-]+):');
final _fileUrl = RegExp(r'^file:(?://(?:localhost)?)?(/.*)$');
final _network = RegExp(r'^[/\\]{2}');

String? hostPath(String source) {
  var path = source;
  try {
    path = Uri.decodeFull(source);
  } on ArgumentError {
    path = source;
  } on FormatException {
    path = source;
  }
  if (_scheme.firstMatch(path)?[1]?.toLowerCase() case final scheme?) {
    final local = scheme == 'file' ? _fileUrl.firstMatch(path)?.group(1) : null;
    if (local == null) return null;
    path = RegExp('^/[a-zA-Z]:').hasMatch(local) ? local.substring(1) : local;
  }
  return path.isEmpty || path.startsWith(_network) ? null : path;
}

typedef ReadPicture = Future<BridgeFileAsset> Function(SessionBackend session);

@immutable
class HostPicture extends ImageProvider<HostPicture> {
  const HostPicture(this.session, this.id, this.read);

  final SessionBackend session;
  final String id;
  final ReadPicture read;

  @override
  Future<HostPicture> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(
    HostPicture key,
    ImageDecoderCallback decode,
  ) => MultiFrameImageStreamCompleter(codec: _load(decode), scale: 1);

  Future<ui.Codec> _load(ImageDecoderCallback decode) async {
    final asset = await read(session);
    return decode(await ui.ImmutableBuffer.fromUint8List(asset.bytes));
  }

  @override
  bool operator ==(Object other) =>
      other is HostPicture &&
      identical(other.session, session) &&
      other.id == id;

  @override
  int get hashCode => Object.hash(session, id);
}

class PictureView extends StatelessWidget {
  const PictureView({
    super.key,
    required this.picture,
    required this.name,
    this.width,
    this.height,
    this.bound,
    this.size,
    this.fit = BoxFit.contain,
  });

  final HostPicture? picture;
  final String name;
  final double? width;
  final double? height;
  final double? bound;
  final Size? size;
  final BoxFit fit;

  Size? get _reserved {
    final (bound, size) = (this.bound, this.size);
    if (bound == null || size == null || size.isEmpty) return null;
    final scale = math.min(1, bound / math.max(size.width, size.height));
    return size * scale.toDouble();
  }

  @override
  Widget build(BuildContext context) {
    final picture = this.picture;
    if (picture == null) return PictureUnavailable(name);
    final reserved = _reserved;
    final (width, height) = (
      this.width ?? reserved?.width,
      this.height ?? reserved?.height,
    );
    final bound = this.bound;
    final pixels =
        ((bound ?? math.max(width ?? 0, height ?? 0) * 2) *
                MediaQuery.devicePixelRatioOf(context))
            .round();
    return Semantics(
      button: true,
      image: true,
      label: name.isEmpty ? 'Preview image' : 'Preview $name',
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.zoomIn,
        child: GestureDetector(
          onTap: () => unawaited(
            showDialog<void>(
              context: context,
              builder: (context) => _Enlarged(picture: picture, name: name),
            ),
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: bound ?? double.infinity,
                maxHeight: bound ?? double.infinity,
              ),
              child: Image(
                image: ResizeImage(
                  picture,
                  width: pixels,
                  height: pixels,
                  policy: ResizeImagePolicy.fit,
                ),
                width: width,
                height: height,
                fit: fit,
                gaplessPlayback: true,
                frameBuilder: (context, child, frame, _) => frame == null
                    ? ColoredBox(
                        color: context.ws.subtle,
                        child: SizedBox(
                          width: width ?? height ?? bound,
                          height: height ?? (bound ?? 0) * 9 / 16,
                        ),
                      )
                    : child,
                errorBuilder: (_, _, _) => PictureUnavailable(name),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class PictureUnavailable extends StatelessWidget {
  const PictureUnavailable(this.name, {super.key});

  final String name;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space2,
      vertical: WsMetrics.space1,
    ),
    decoration: roundedBox(context.ws.subtle),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        Icon(LucideIcons.triangleAlert, size: 14, color: context.ws.textMuted),
        Flexible(
          child: Text(
            ['Image unavailable', if (name.isNotEmpty) name].join(' · '),
            style: smallStyle(context.ws.textMuted),
          ),
        ),
      ],
    ),
  );
}

class _Enlarged extends StatelessWidget {
  const _Enlarged({required this.picture, required this.name});

  final HostPicture picture;
  final String name;

  @override
  Widget build(BuildContext context) => PreviewDialog(
    name: name,
    child: InteractiveViewer(
      maxScale: 8,
      child: Image(
        image: picture,
        errorBuilder: (_, _, _) => PictureUnavailable(name),
      ),
    ),
  );
}

class PreviewDialog extends StatelessWidget {
  const PreviewDialog({
    super.key,
    required this.name,
    required this.child,
    this.actions = const [],
  });

  final String name;
  final List<Widget> actions;
  final Widget child;

  @override
  Widget build(BuildContext context) => Dialog(
    insetPadding: const EdgeInsets.all(WsMetrics.space8),
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space3,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  name,
                  overflow: TextOverflow.ellipsis,
                  style: compactStyle(context.ws.text, WsMetrics.fwMedium),
                ),
              ),
              ...actions,
              LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Close preview',
                onPressed: () => Navigator.of(context).pop(),
              ),
            ],
          ),
          Flexible(child: child),
        ],
      ),
    ),
  );
}
