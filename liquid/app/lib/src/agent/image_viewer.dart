import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'image_drawing.dart';
import 'image_marks.dart';

typedef ViewedImage = ({
  String name,
  Uint8List bytes,
  Future<void> Function(String name, Uint8List png)? onDraw,
});

Future<void> showImageViewer(
  BuildContext context, {
  required Listenable changes,
  required List<ViewedImage> Function() images,
  int index = 0,
}) => showOwnedDialog(
  context: context,
  builder: (_) => ImageViewer(changes: changes, images: images, index: index),
);

class ImageViewer extends StatefulWidget {
  const ImageViewer({
    super.key,
    required this.changes,
    required this.images,
    required this.index,
  });

  final Listenable changes;
  final List<ViewedImage> Function() images;
  final int index;

  @override
  State<ImageViewer> createState() => _ImageViewerState();
}

class _ImageViewerState extends State<ImageViewer> {
  late var _index = widget.index;
  final _focus = FocusNode(debugLabel: 'Image viewer');
  Uint8List? _decoding;
  ui.Image? _decoded;
  ImageDrawing? _drawing;

  List<ViewedImage> get _images => widget.images();

  ViewedImage get _shown => _images[_index % _images.length];

  @override
  void initState() {
    super.initState();
    widget.changes.addListener(_changed);
    unawaited(_decode());
  }

  @override
  void dispose() {
    widget.changes.removeListener(_changed);
    _drawing?.dispose();
    _decoded?.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    if (_images.isEmpty) return _close();
    unawaited(_decode());
    setState(() {});
  }

  Future<void> _decode() async {
    final bytes = _shown.bytes;
    if (identical(bytes, _decoding)) return;
    _decoding = bytes;
    final ui.Image image;
    try {
      image = await decodeImageFromList(bytes);
    } on Object catch (_) {
      return;
    }
    if (!mounted || !identical(bytes, _decoding)) return image.dispose();
    _stopDrawing();
    _decoded?.dispose();
    setState(() => _decoded = image);
  }

  void _close() => Navigator.of(context).pop();

  void _draw() => setState(
    () => _drawing = ImageDrawing(_decoded!, themeColor: context.ws.accent),
  );

  void _stopDrawing() {
    final drawing = _drawing;
    if (drawing == null) return;
    setState(() => _drawing = null);
    WidgetsBinding.instance.addPostFrameCallback((_) => drawing.dispose());
  }

  void _cancelDrawing() {
    _stopDrawing();
    _focus.requestFocus();
  }

  void _step(int by) {
    final count = _images.length;
    if (count < 2 || (_drawing?.dirty ?? false)) return;
    _cancelDrawing();
    setState(() {
      _index = (_index + by + count) % count;
      _decoded?.dispose();
      _decoded = null;
    });
    unawaited(_decode());
  }

  Future<void> _done() async {
    final drawing = _drawing!;
    if (drawing.saving) return;
    drawing.finishLabel();
    _focus.requestFocus();
    if (!drawing.dirty) return _stopDrawing();
    final shown = _shown;
    final saved = await drawing.save(
      (png) => shown.onDraw!(drawnName(shown.name), png),
    );
    if (mounted && saved && identical(_drawing, drawing)) _stopDrawing();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final drawing = _drawing;
    final key = event.logicalKey;
    if (drawing?.labelAt != null) {
      if (key != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
      drawing!.cancelLabel();
      _focus.requestFocus();
      return KeyEventResult.handled;
    }
    final keyboard = HardwareKeyboard.instance;
    if (drawing != null &&
        keyboard.isMetaPressed &&
        key == LogicalKeyboardKey.keyZ) {
      drawing.undo();
      return KeyEventResult.handled;
    }
    if (keyboard.isMetaPressed ||
        keyboard.isAltPressed ||
        keyboard.isShiftPressed ||
        keyboard.isControlPressed) {
      return KeyEventResult.ignored;
    }
    switch (key) {
      case LogicalKeyboardKey.escape:
        if (drawing == null) {
          _close();
        } else if (!drawing.saving) {
          _cancelDrawing();
        }
      case LogicalKeyboardKey.arrowLeft:
        _step(-1);
      case LogicalKeyboardKey.arrowRight:
        _step(1);
      case LogicalKeyboardKey.enter
          when drawing != null && _focus.hasPrimaryFocus:
        unawaited(_done());
      case LogicalKeyboardKey.keyD when drawing != null:
        drawing.choose(DrawingTool.draw);
      case LogicalKeyboardKey.keyA when drawing != null:
        drawing.choose(DrawingTool.arrow);
      case LogicalKeyboardKey.keyT when drawing != null:
        drawing.choose(DrawingTool.text);
      case LogicalKeyboardKey.keyE when drawing != null:
        drawing.choose(DrawingTool.erase);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Widget _bar(ViewedImage shown, int count) {
    final ws = context.ws;
    final drawing = _drawing;
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space1,
      ),
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          if (drawing == null) ...[
            Flexible(
              child: Semantics(
                liveRegion: true,
                child: Text(
                  count > 1
                      ? '${shown.name} (${_index % count + 1}/$count)'
                      : shown.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: uiStyle(ws.text),
                ),
              ),
            ),
            if (shown.onDraw != null)
              LiquidIconButton(
                icon: LucideIcons.pencil,
                tooltip: 'Draw on image',
                disabledReason: 'The image is still loading',
                onPressed: _decoded == null ? null : _draw,
              ),
            LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: 'Close image preview',
              onPressed: _close,
            ),
          ] else ...[
            Flexible(
              child: DrawingToolbar(
                drawing: drawing,
                onDone: () => unawaited(_done()),
              ),
            ),
            ListenableBuilder(
              listenable: drawing,
              builder: (context, _) => LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Cancel drawing',
                disabledReason: savingDrawing,
                onPressed: drawing.saving ? null : _cancelDrawing,
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _picture(ViewedImage shown) {
    final image = Image.memory(
      shown.bytes,
      fit: BoxFit.contain,
      gaplessPlayback: true,
      errorBuilder: (context, _, _) => Text(
        'This image could not be shown.',
        style: uiStyle(context.ws.onKey),
      ),
    );
    final decoded = _decoded;
    if (decoded == null) return image;
    final drawing = _drawing;
    final size = Size(decoded.width.toDouble(), decoded.height.toDouble());
    return LayoutBuilder(
      builder: (context, room) {
        final fit = math.min(
          1.0,
          math.min(room.maxWidth / size.width, room.maxHeight / size.height),
        );
        return SizedBox.fromSize(
          size: size * fit,
          child: InteractiveViewer(
            key: ObjectKey(decoded),
            maxScale: 8,
            panEnabled: drawing == null,
            scaleEnabled: drawing == null,
            child: Stack(
              fit: StackFit.expand,
              children: [
                image,
                if (drawing != null)
                  DrawingSurface(drawing: drawing, name: shown.name),
              ],
            ),
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final images = _images;
    if (images.isEmpty) return const SizedBox.shrink();
    final shown = _shown;
    Widget step(IconData icon, String tooltip, int by) => DecoratedBox(
      decoration: roundedBox(context.ws.surface, border: context.ws.border),
      child: LiquidIconButton(
        icon: icon,
        tooltip: tooltip,
        onPressed: () => _step(by),
      ),
    );
    return Focus(
      focusNode: _focus,
      autofocus: true,
      onKeyEvent: _key,
      child: Semantics(
        label: 'Expanded image preview',
        child: Material(
          type: MaterialType.transparency,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: _drawing == null ? _close : null,
            child: Padding(
              padding: const EdgeInsets.all(WsMetrics.space6),
              child: Column(
                spacing: WsMetrics.space3,
                children: [
                  GestureDetector(
                    onTap: () {},
                    child: _bar(shown, images.length),
                  ),
                  Expanded(
                    child: Row(
                      spacing: WsMetrics.space3,
                      children: [
                        if (images.length > 1)
                          step(LucideIcons.chevronLeft, 'Previous media', -1),
                        Expanded(
                          child: Center(
                            child: GestureDetector(
                              onTap: () {},
                              child: _picture(shown),
                            ),
                          ),
                        ),
                        if (images.length > 1)
                          step(LucideIcons.chevronRight, 'Next media', 1),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
