import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'glass.dart';
import 'seam_lights.dart';
import 'theme.dart';
import 'tokens.g.dart';

export 'seam_lights.dart' show SeamChange, SeamLights;

const _edge = 1.0;
const _lightFrom = -60.0;
const _lightTurn = 360.0;

class const LightSeam({
  super.key,
  required final SeamLights lights,
  required final SeamChange? change,
  final double radius = WsMetrics.radius,
  final EdgeInsets room = .zero,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<LightSeam> createState() => _LightSeamState();
}

class _LightSeamState() extends State<LightSeam> implements SeamPlace {
  SeamRun? _run;
  var _shown = false;

  @override
  SeamChange get change => widget.change!;

  @override
  RenderBox? get box => TickerMode.valuesOf(context).enabled
      ? context.findRenderObject() as RenderBox?
      : null;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) _stop();
    if (_shown) return;
    _shown = true;
    if (widget.change != null) widget.lights.show(this);
  }

  @override
  void didUpdateWidget(LightSeam old) {
    super.didUpdateWidget(old);
    if (old.change == widget.change && old.lights == widget.lights) return;
    old.lights.hide(this);
    _stop();
    if (widget.change != null) widget.lights.show(this);
  }

  @override
  void dispose() {
    widget.lights.hide(this);
    _stop();
    super.dispose();
  }

  void _stop() {
    _run?.removeListener(_ran);
    _run = null;
  }

  @override
  void light(SeamRun run) {
    if (MediaQuery.disableAnimationsOf(context)) return;
    setState(() => _run = run..addListener(_ran));
  }

  void _ran() {
    if (_run!.over) setState(_stop);
  }

  @override
  Widget build(BuildContext context) {
    final change = widget.change;
    final ws = context.ws;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    final box = (room: widget.room, radius: widget.radius);
    return ListenableBuilder(
      listenable: increaseContrast,
      builder: (context, child) => Stack(
        clipBehavior: .none,
        fit: .passthrough,
        children: [
          child!,
          if (change != null)
            Positioned.fill(
              child: CustomPaint(
                foregroundPainter:
                    increaseContrast.value || MediaQuery.highContrastOf(context)
                    ? _SolidEdge(box, ws.tide)
                    : _GlowingEdge(box, ws.seam, ws.seamGlow, dpr),
              ),
            ),
          if (_run case final run?)
            Positioned.fill(
              child: RepaintBoundary(
                child: CustomPaint(foregroundPainter: _Light(box, ws, run)),
              ),
            ),
        ],
      ),
      child: widget.child,
    );
  }
}

typedef _Box = ({EdgeInsets room, double radius});

RRect _outline(_Box box, Size size) {
  final rect = box.room.inflateRect(Offset.zero & size).inflate(_edge);
  return .fromRectAndRadius(
    rect,
    .circular(
      math.min(
        math.max(box.radius + box.room.top + _edge, 0),
        rect.shortestSide / 2,
      ),
    ),
  );
}

void _paintEdge(Canvas canvas, RRect outline, Color color) =>
    canvas.drawDRRect(outline, outline.deflate(_edge), Paint()..color = color);

class const _SolidEdge(final _Box box, final Color color)
    extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) =>
      _paintEdge(canvas, _outline(box, size), color);

  @override
  bool shouldRepaint(_SolidEdge old) => old.box != box || old.color != color;
}

class const _GlowingEdge(
  final _Box box,
  final Color edge,
  final Color glow,
  final double dpr,
) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final outline = _outline(box, size);
    final drawn = _Drawn.of((
      edge: edge,
      glow: glow,
      radius: outline.blRadiusX,
      dpr: dpr,
    ));
    final to = outline.outerRect.inflate(_Drawn.reach);
    canvas
      ..save()
      ..scale(1 / dpr)
      ..drawImageNine(
        drawn.image,
        drawn.middle,
        .fromLTRB(to.left * dpr, to.top * dpr, to.right * dpr, to.bottom * dpr),
        Paint()..filterQuality = .medium,
      )
      ..restore();
  }

  @override
  bool shouldRepaint(_GlowingEdge old) =>
      old.box != box || old.edge != edge || old.glow != glow || old.dpr != dpr;
}

typedef _Kind = ({Color edge, Color glow, double radius, double dpr});

class const _Drawn(final ui.Image image, final Rect middle) {
  static const reach = 1.5 * WsMetrics.seamBlur;
  static const _straight = 4.0;
  static const _most = 24;
  static final _kept = <_Kind, _Drawn>{};

  static _Drawn of(_Kind kind) {
    if (_kept[kind] case final drawn?) return drawn;
    if (_kept.length == _most) {
      _kept.remove(_kept.keys.first)!.image.dispose();
    }
    return _kept[kind] = _draw(kind);
  }

  static _Drawn _draw(_Kind kind) {
    final (:edge, :glow, :radius, :dpr) = kind;
    final pixels = (2 * (reach + radius + _straight) * dpr).ceil();
    final side = pixels / dpr;
    final outline = RRect.fromRectAndRadius(
      .fromLTWH(0, 0, side, side).deflate(reach),
      .circular(radius),
    );
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder)..scale(dpr);
    canvas
      ..save()
      ..clipPath(
        Path()
          ..fillType = .evenOdd
          ..addRect(.fromLTWH(0, 0, side, side))
          ..addRRect(outline),
      )
      ..drawRRect(
        outline,
        Paint()
          ..color = glow
          ..maskFilter = const .blur(.normal, WsMetrics.seamBlur / 2),
      )
      ..restore();
    _paintEdge(canvas, outline, edge);
    final picture = recorder.endRecording();
    final image = picture.toImageSync(pixels, pixels);
    picture.dispose();
    final center = (pixels / 2).floorToDouble();
    return _Drawn(image, .fromLTWH(center, center, 1, 1));
  }
}

class _Light(final _Box box, final WsPalette ws, final SeamRun run)
    extends CustomPainter {
  this : super(repaint: run);

  static final _shown = TweenSequence([
    TweenSequenceItem(tween: Tween(begin: 0.0, end: 1.0), weight: 12),
    TweenSequenceItem(tween: ConstantTween(1.0), weight: 64),
    TweenSequenceItem(tween: Tween(begin: 1.0, end: 0.0), weight: 24),
  ]);

  @override
  void paint(Canvas canvas, Size size) {
    final outline = _outline(box, size);
    final angle =
        _lightFrom + _lightTurn * WsMetrics.easeSeam.transform(run.value);
    final tide = ws.tide;
    canvas.drawRRect(
      outline.deflate(WsMetrics.seamLight / 2),
      Paint()
        ..style = .stroke
        ..strokeWidth = WsMetrics.seamLight
        ..color = .fromRGBO(0, 0, 0, _shown.transform(run.value))
        ..shader = SweepGradient(
          colors: [
            tide.withValues(alpha: 0),
            tide.withValues(alpha: 0),
            tide.withValues(alpha: 0.3),
            tide,
            ws.seamTip,
            ws.seamTip.withValues(alpha: 0),
          ],
          stops: const [0, 0.5, 0.66, 0.88, 0.97, 1],
          transform: GradientRotation((angle - 90) * math.pi / 180),
        ).createShader(outline.outerRect),
    );
  }

  @override
  bool shouldRepaint(_Light old) =>
      old.box != box || old.ws != ws || old.run != run;
}
