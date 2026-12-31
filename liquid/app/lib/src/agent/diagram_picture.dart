import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../downloads_folder.dart';
import '../controls.dart';
import '../theme/look.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'bounded_picture.dart';
import 'diagram_page.dart';
import 'html_render.dart' show cssHex;
import 'image_viewer.dart';

const _settle = Duration(milliseconds: 150);

class const DiagramPicture({
  super.key,
  required final String source,
  required final Widget code,
}) extends StatefulWidget {
  @override
  State<DiagramPicture> createState() => _DiagramPictureState();
}

class _DiagramPictureState() extends State<DiagramPicture> {
  double? _room;
  double? _next;
  Timer? _resizing;
  ValueListenable<Diagram?>? _asked;
  ValueListenable<Diagram?>? _large;
  DrawnDiagram? _last;
  String? _refusal;

  @override
  void didUpdateWidget(DiagramPicture old) {
    super.didUpdateWidget(old);
    if (widget.source == old.source) return;
    _large?.removeListener(_enlarged);
    _asked = _last = _large = _refusal = null;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _asked = null;
  }

  @override
  void dispose() {
    _resizing?.cancel();
    _large?.removeListener(_enlarged);
    super.dispose();
  }

  double _roomFor(double width) {
    final room = _room ??= width;
    if (width == (_next ?? room)) return room;
    _resizing?.cancel();
    _next = width == room ? null : width;
    if (_next != null) {
      _resizing = Timer(_settle, () {
        setState(() {
          _room = width;
          _next = _asked = null;
        });
      });
    }
    return room;
  }

  DiagramWish _wish(BuildContext context, double room) => diagramWish(
    widget.source,
    room,
    MediaQuery.devicePixelRatioOf(context),
    context.ws,
    context.look,
  );

  void _expand() {
    if (_large != null) return;
    setState(() => _refusal = null);
    final large = _large = DiagramPage.shared.draw(
      _wish(context, _room!).enlarged(),
    );
    large.addListener(_enlarged);
    if (large.value != null) _enlarged();
  }

  void _enlarged() {
    final diagram = _large!.value!;
    _large!.removeListener(_enlarged);
    _large = null;
    switch (diagram) {
      case UndrawnDiagram(:final message):
        setState(() => _refusal = message);
      case DrawnDiagram(:final image):
        final picture = BoundedPicture(image);
        unawaited(
          showImageViewer(
            context,
            images: () => [
              (
                name: 'Mermaid diagram',
                picture: picture,
                onDraw: null,
                onDownload: () =>
                    unawaited(Downloads.save('Mermaid diagram.png', image)),
              ),
            ],
          ),
        );
    }
  }

  Widget _picture(DrawnDiagram diagram, double room) {
    final width = diagram.fixed || diagram.width < room ? diagram.width : room;
    final shape = RoundedRectangleBorder(
      borderRadius: .circular(WsMetrics.radius),
    );
    final picture = ChromeButton(
      label: 'Expand diagram',
      cursor: SystemMouseCursors.zoomIn,
      onPressed: _expand,
      builder: (context, _, focused) => FocusRing(
        shown: focused,
        shape: shape,
        child: Stack(
          children: [
            Positioned.fill(
              child: ExcludeSemantics(
                child: FittedBox(
                  fit: .fill,
                  child: Text(
                    widget.source,
                    style: monoStyle(context)
                        .copyWith(color: Colors.transparent),
                  ),
                ),
              ),
            ),
            Image(
              image: BoundedPicture(diagram.image),
              width: width,
              height: width * diagram.height / diagram.width,
              fit: .fill,
              filterQuality: .medium,
              gaplessPlayback: true,
              errorBuilder: unshownPicture,
            ),
          ],
        ),
      ),
    );
    final shown = width > room
        ? SingleChildScrollView(scrollDirection: .horizontal, child: picture)
        : Center(heightFactor: 1, child: picture);
    final refusal = _refusal;
    if (refusal == null) return shown;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space3,
      children: [shown, _said(refusal)],
    );
  }

  Widget _said(String message) => Text(
    'Unable to render diagram: $message',
    style: smallStyle(context.ws.danger),
  );

  Widget _refused(UndrawnDiagram refused) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space3,
    children: [
      Row(
        spacing: WsMetrics.space2,
        children: [
          Expanded(child: _said(refused.message)),
          if (refused.again)
            GhostButton(
              label: 'Retry',
              onPressed: () => setState(() => _asked = null),
            ),
        ],
      ),
      widget.code,
    ],
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final room = _roomFor(box.maxWidth);
      return ValueListenableBuilder(
        valueListenable: _asked ??= DiagramPage.shared.draw(
          _wish(this.context, room),
        ),
        builder: (context, diagram, _) => switch (diagram ?? _last) {
          null => widget.code,
          final DrawnDiagram drawn => _picture(_last = drawn, box.maxWidth),
          final UndrawnDiagram refused => _refused(refused),
        },
      );
    },
  );
}

DiagramWish diagramWish(
  String source,
  double room,
  double density,
  WsPalette ws,
  Look look,
) {
  String fonts(List<String> names) =>
      names.map((name) => name.contains(' ') ? '"$name"' : name).join(', ');
  return DiagramWish(
    source: source.trim(),
    room: room,
    density: density,
    fonts: (
      text: fonts([
        if (look.interfaceFont.isNotEmpty) look.interfaceFont,
        ...WsMetrics.fontUi,
      ]),
      code: fonts(look.codeFonts),
    ),
    colors: {
      'bg': cssHex(ws.card),
      'fg': cssHex(ws.text),
      'muted': cssHex(ws.textMuted),
      'line': cssHex(ws.textMuted),
      'surface': cssHex(ws.recess),
      'surface-alt': cssHex(ws.field),
      'border': cssHex(ws.borderStrong),
      'accent': cssHex(ws.accent),
      'critical': cssHex(ws.danger),
    },
  );
}
