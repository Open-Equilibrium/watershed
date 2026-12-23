import 'dart:async';

import 'package:flutter/material.dart';

import '../browser/keep_download.dart';
import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'bounded_picture.dart';
import 'diagram_page.dart';
import 'html_render.dart' show cssHex;
import 'image_viewer.dart';

const _settle = Duration(milliseconds: 150);

class DiagramPicture extends StatefulWidget {
  const DiagramPicture({super.key, required this.source, required this.code});

  final String source;
  final Widget code;

  @override
  State<DiagramPicture> createState() => _DiagramPictureState();
}

class _DiagramPictureState extends State<DiagramPicture> {
  double? _room;
  Timer? _resizing;
  DrawnDiagram? _last;
  var _opening = false;

  @override
  void didUpdateWidget(DiagramPicture old) {
    super.didUpdateWidget(old);
    if (widget.source != old.source) _last = null;
  }

  @override
  void dispose() {
    _resizing?.cancel();
    super.dispose();
  }

  double _roomFor(double width) {
    final room = _room;
    if (room == width || (room != null && _last == null)) return room!;
    _resizing?.cancel();
    if (room == null) return _room = width;
    _resizing = Timer(_settle, () => setState(() => _room = width));
    return room;
  }

  DiagramWish _wish(BuildContext context, double room) {
    final ws = context.ws;
    final look = context.look;
    String fonts(List<String> names) =>
        names.map((name) => name.contains(' ') ? '"$name"' : name).join(', ');
    return DiagramWish(
      source: widget.source.trim(),
      room: room,
      density: MediaQuery.devicePixelRatioOf(context),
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

  Future<void> _expand(DiagramWish wish) async {
    if (_opening) return;
    _opening = true;
    final large = DiagramPage.shared.draw(wish.enlarged());
    if (large.value == null) {
      final drawn = Completer<void>();
      large.addListener(drawn.complete);
      await drawn.future;
      large.removeListener(drawn.complete);
    }
    _opening = false;
    final diagram = large.value;
    if (!mounted || diagram is! DrawnDiagram) return;
    final picture = BoundedPicture(diagram.image);
    await showImageViewer(
      context,
      images: () => [
        (
          name: 'Mermaid diagram',
          picture: picture,
          onDraw: null,
          onDownload: () =>
              unawaited(saveToDownloads('Mermaid diagram.png', diagram.image)),
        ),
      ],
    );
  }

  Widget _picture(DrawnDiagram diagram, DiagramWish wish, double room) {
    final width = diagram.fixed || diagram.width < room ? diagram.width : room;
    final shape = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(WsMetrics.radius),
    );
    final picture = ChromeButton(
      label: 'Expand diagram',
      cursor: SystemMouseCursors.zoomIn,
      onPressed: () => unawaited(_expand(wish)),
      builder: (context, _, focused) => FocusRing(
        shown: focused,
        shape: shape,
        child: Stack(
          children: [
            Positioned.fill(
              child: ExcludeSemantics(
                child: FittedBox(
                  fit: BoxFit.fill,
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
              fit: BoxFit.fill,
              filterQuality: FilterQuality.medium,
              gaplessPlayback: true,
              errorBuilder: unshownPicture,
            ),
          ],
        ),
      ),
    );
    return width > room
        ? SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: picture,
          )
        : Center(heightFactor: 1, child: picture);
  }

  Widget _refused(UndrawnDiagram refused, DiagramWish wish) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space3,
    children: [
      Row(
        spacing: WsMetrics.space2,
        children: [
          Expanded(
            child: Text(
              'Unable to render diagram: ${refused.message}',
              style: smallStyle(context.ws.danger),
            ),
          ),
          if (refused.again)
            GhostButton(
              label: 'Retry',
              onPressed: () => setState(() => DiagramPage.shared.forget(wish)),
            ),
        ],
      ),
      widget.code,
    ],
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final wish = _wish(context, _roomFor(box.maxWidth));
      return ValueListenableBuilder(
        valueListenable: DiagramPage.shared.draw(wish),
        builder: (context, diagram, _) => switch (diagram ?? _last) {
          null => widget.code,
          final DrawnDiagram drawn => _picture(
            _last = drawn,
            wish,
            box.maxWidth,
          ),
          final UndrawnDiagram refused => _refused(refused, wish),
        },
      );
    },
  );
}
