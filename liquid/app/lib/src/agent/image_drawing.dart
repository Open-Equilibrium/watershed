import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'image_marks.dart';
import 'key_pastes.dart';

enum DrawingTool {
  draw('Draw', 'Draw freehand (D)', LucideIcons.pencil),
  arrow('Arrow', 'Draw an arrow (A)', LucideIcons.moveUpRight),
  text('Text', 'Add a text label (T)', LucideIcons.type),
  erase('Erase', 'Erase a stroke (E)', LucideIcons.eraser);

  const DrawingTool(this.label, this.tooltip, this.icon);

  final String label;
  final String tooltip;
  final IconData icon;
}

const savingDrawing = 'Saving the drawing…';

const _lineWidth = 4.0;
const _labelSize = 20.0;
const _white = Color(0xffffffff);
const _black = Color(0xff000000);
const _colors = [
  (null, 'Theme color'),
  (Color(0xffef4444), 'Red'),
  (Color(0xfff59e0b), 'Orange'),
  (Color(0xff22c55e), 'Green'),
  (_white, 'White'),
  (_black, 'Black'),
];

typedef _Label = ({Offset anchor, double size});

class ImageDrawing extends ChangeNotifier {
  ImageDrawing(this.image, {required this.themeColor});

  final ui.Image image;
  final Color themeColor;
  final label = TextEditingController();
  var _tool = DrawingTool.draw;
  Color? _picked;
  var _marks = const <ImageMark>[];
  final _before = <List<ImageMark>>[];
  _Label? _labelled;
  Offset? _from;
  ImageMark? _live;
  var saving = false;
  var failed = false;
  var _closed = false;

  Size get size => Size(image.width.toDouble(), image.height.toDouble());

  DrawingTool get tool => _tool;

  Color? get picked => _picked;

  Color get color => _picked ?? themeColor;

  Color get _outline => _picked == null || _picked == _black
      ? _white.withValues(alpha: 0.85)
      : _black.withValues(alpha: 0.6);

  Offset? get labelAt => _labelled?.anchor;

  bool get canUndo => (_labelled != null || _before.isNotEmpty) && !saving;

  bool get dirty => _marks.isNotEmpty || _live != null || _labelMark != null;

  List<ImageMark> get shown => [..._marks, ?_labelMark, ?_live];

  ImageMark? get _labelMark {
    final at = _labelled;
    final text = label.text.trim();
    if (at == null || text.isEmpty) return null;
    return DrawnText.at(
      at.anchor,
      text,
      color: color,
      outline: _outline,
      size: at.size,
      image: size,
    );
  }

  @override
  void dispose() {
    _closed = true;
    label.dispose();
    super.dispose();
  }

  void _commit(List<ImageMark> next) {
    _before.add(_marks);
    _marks = next;
    notifyListeners();
  }

  void typed() => notifyListeners();

  void finishLabel() {
    final mark = _labelMark;
    _labelled = null;
    label.clear();
    mark == null ? notifyListeners() : _commit([..._marks, mark]);
  }

  void cancelLabel() {
    _labelled = null;
    label.clear();
    notifyListeners();
  }

  void choose(DrawingTool next) {
    finishLabel();
    _tool = next;
    notifyListeners();
  }

  void pickColor(Color? next) {
    _picked = next;
    if (_tool == DrawingTool.erase) _tool = DrawingTool.draw;
    notifyListeners();
  }

  void undo() {
    if (!canUndo) return;
    if (_labelled != null) return cancelLabel();
    _marks = _before.removeLast();
    notifyListeners();
  }

  void press(Offset at, double scale) {
    if (saving) return;
    switch (_tool) {
      case DrawingTool.erase:
        final index = _marks.lastIndexWhere((mark) => mark.covers(at));
        if (index >= 0) _commit([..._marks]..removeAt(index));
      case DrawingTool.text:
        finishLabel();
        _labelled = (anchor: at, size: _labelSize * scale);
        notifyListeners();
      case DrawingTool.draw || DrawingTool.arrow:
        _from = at;
    }
  }

  void drag(Offset at, double scale) {
    final from = _from;
    if (from == null) return;
    final to = Offset(at.dx.clamp(0, size.width), at.dy.clamp(0, size.height));
    final width = _lineWidth * scale;
    _live = switch (_live) {
      final DrawnLine line => DrawnLine(line.color, width, [
        ...line.points,
        to,
      ]),
      _ when _tool == DrawingTool.arrow => DrawnArrow(color, width, from, to),
      _ => DrawnLine(color, width, [from, to]),
    };
    notifyListeners();
  }

  void release() {
    final live = _live;
    _from = null;
    _live = null;
    if (live == null) return;
    live is DrawnArrow && live.tooShort
        ? notifyListeners()
        : _commit([..._marks, live]);
  }

  Future<bool> save(Future<void> Function(Uint8List bytes) store) async {
    saving = true;
    failed = false;
    notifyListeners();
    try {
      await store(await drawOn(image, _marks));
      return true;
    } on Object {
      failed = true;
      return false;
    } finally {
      saving = false;
      if (!_closed) notifyListeners();
    }
  }
}

class DrawingSurface extends StatelessWidget {
  const DrawingSurface({super.key, required this.drawing, required this.name});

  static const _fieldWidth = 192.0;

  final ImageDrawing drawing;
  final String name;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) => ListenableBuilder(
      listenable: drawing,
      builder: (context, _) {
        final scale = drawing.size.width / room.maxWidth;
        final field = drawing.labelAt == null ? null : drawing.labelAt! / scale;
        return Stack(
          children: [
            Positioned.fill(
              child: Semantics(
                image: true,
                label: 'Draw on $name',
                child: MouseRegion(
                  cursor: switch (drawing.tool) {
                    DrawingTool.draw ||
                    DrawingTool.arrow => SystemMouseCursors.precise,
                    DrawingTool.text => SystemMouseCursors.text,
                    DrawingTool.erase => SystemMouseCursors.click,
                  },
                  child: Listener(
                    key: const Key('drawing surface'),
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (event) =>
                        drawing.press(event.localPosition * scale, scale),
                    onPointerMove: (event) =>
                        drawing.drag(event.localPosition * scale, scale),
                    onPointerUp: (_) => drawing.release(),
                    onPointerCancel: (_) => drawing.release(),
                    child: CustomPaint(
                      painter: _MarksPainter(drawing.shown, drawing.size),
                    ),
                  ),
                ),
              ),
            ),
            if (field != null)
              Positioned(
                left: field.dx.clamp(
                  0,
                  (room.maxWidth - _fieldWidth).clamp(0, double.infinity),
                ),
                top: field.dy > room.maxHeight / 2
                    ? (field.dy - 36).clamp(0, double.infinity)
                    : field.dy + 28,
                width: _fieldWidth,
                child: Material(
                  color: context.ws.surface,
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                  child: Padding(
                    padding: const EdgeInsets.all(WsMetrics.space2),
                    child: WithoutKeys(
                      builder: (keys) => TextField(
                        key: const Key('drawing label'),
                        controller: drawing.label,
                        autofocus: true,
                        style: uiStyle(context.ws.text),
                        decoration: const InputDecoration.collapsed(
                          hintText: 'Text label',
                        ),
                        onChanged: (_) => drawing.typed(),
                        onSubmitted: (_) => drawing.finishLabel(),
                        inputFormatters: [keys],
                        contextMenuBuilder: keys.menu,
                      ),
                    ),
                  ),
                ),
              ),
          ],
        );
      },
    ),
  );
}

class _MarksPainter extends CustomPainter {
  const _MarksPainter(this.marks, this.image);

  final List<ImageMark> marks;
  final Size image;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / image.width, size.height / image.height);
    for (final mark in marks) {
      mark.paint(canvas, image);
    }
  }

  @override
  bool shouldRepaint(_MarksPainter old) => true;
}

class DrawingToolbar extends StatelessWidget {
  const DrawingToolbar({
    super.key,
    required this.drawing,
    required this.onDone,
  });

  final ImageDrawing drawing;
  final VoidCallback onDone;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: drawing,
    builder: (context, _) {
      final ws = context.ws;
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            alignment: WrapAlignment.center,
            spacing: WsMetrics.space1,
            children: [
              for (final tool in DrawingTool.values)
                LiquidIconButton(
                  icon: tool.icon,
                  tooltip: tool.tooltip,
                  on: tool == drawing.tool,
                  onPressed: () => drawing.choose(tool),
                ),
              for (final (color, name) in _colors)
                Semantics(
                  selected: color == drawing.picked,
                  child: Tooltip(
                    message: name,
                    child: InkWell(
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                      onTap: () => drawing.pickColor(color),
                      child: Container(
                        width: 28,
                        height: 28,
                        alignment: Alignment.center,
                        decoration: roundedBox(
                          color == drawing.picked ? ws.selected : null,
                        ),
                        child: Container(
                          width: 16,
                          height: 16,
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: color ?? drawing.themeColor,
                            border: Border.all(color: ws.borderStrong),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              LiquidIconButton(
                icon: LucideIcons.undo2,
                tooltip: 'Undo',
                disabledReason: 'Nothing to undo',
                onPressed: drawing.canUndo ? drawing.undo : null,
              ),
              PrimaryButton(
                label: 'Done',
                disabledReason: savingDrawing,
                onPressed: drawing.saving ? null : onDone,
              ),
            ],
          ),
          if (drawing.failed)
            Text(
              'The drawing could not be saved. Try again or cancel.',
              style: smallStyle(ws.danger),
            ),
        ],
      );
    },
  );
}
