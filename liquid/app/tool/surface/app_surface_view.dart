import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'app_held.dart';
import 'app_surface.dart';

class const AppSurfaceView({
  super.key,
  required final AppHeld app,
  required final Json around,
  required final void Function(Json said) onSaid,
  required final String name,
  final double? height,
}) extends StatefulWidget {
  @override
  State<AppSurfaceView> createState() => AppSurfaceViewState();
}

class AppSurfaceViewState() extends State<AppSurfaceView> {
  late final _focus = FocusNode(debugLabel: 'app');
  ScrollPosition? _scroll;
  bool _inside = false;
  Offset? _pressed;
  double _slice = 0;

  AppHeld get _app => widget.app;

  @override
  void initState() {
    super.initState();
    _app
      ..sight = _sight
      ..place = _place
      ..heard = _heard
      ..addListener(_changed);
  }

  AppSurface? _placed;
  bool _queued = false;

  void _moved() {
    if (Platform.isMacOS || _queued) return;
    _queued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _queued = false;
      if (mounted) _move();
    });
  }

  void _move() {
    final h = _app.height ?? 0;
    if (!_app.drawn || !_app.live) return;
    final sight = _sight();
    if (sight == null) return;
    final next = (sight.$1 - 512).clamp(0.0, (h - 2048).clamp(0.0, double.infinity)).roundToDouble();
    if (next == _slice && _placed == _app.surface) return;
    _placed = _app.surface;
    _app.tell('slice', {'top': next});
    setState(() => _slice = next);
  }

  void _changed() {
    _moved();
    if (mounted) setState(() {});
  }

  Rect? _place() {
    final box = mounted ? context.findRenderObject() : null;
    if (box is! RenderBox || !box.hasSize || !box.attached) return null;
    return box.localToGlobal(.zero) & box.size;
  }

  (double, double)? _sight() {
    if (!mounted) return null;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize || !box.attached) return null;
    final port = RenderAbstractViewport.maybeOf(box) as RenderBox?;
    if (port == null) return (0, box.size.height);
    return (-box.localToGlobal(.zero, ancestor: port).dy, port.size.height);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final next = Scrollable.maybeOf(context)?.position;
    if (next != _scroll) {
      _scroll?.removeListener(_app.surfaces.scrolled);
      _scroll?.removeListener(_moved);
      _scroll = next
        ?..addListener(_app.surfaces.scrolled)
        ..addListener(_moved);
    }
    _app.window = MediaQuery.sizeOf(context).height;
  }

  @override
  void didUpdateWidget(AppSurfaceView old) {
    super.didUpdateWidget(old);
    if ('${old.around}' != '${widget.around}') _app.renew(widget.around);
  }

  void _heard(Json said) {
    switch (said['type']) {
      case 'leave':
        _inside = false;
        unawaited(_app.surface?.focus(on: false));
        said['back'] == true ? _focus.previousFocus() : _focus.nextFocus();
      case 'taken':
        _inside = true;
        _focus.requestFocus();
      case 'wheel':
        final by = (said['by']! as num).toDouble();
        if (_scroll case final at?) {
          at.jumpTo(
            (at.pixels + by).clamp(at.minScrollExtent, at.maxScrollExtent),
          );
        }
      default:
        widget.onSaid(said);
    }
  }

  Future<void> _focused(bool on) async {
    _app.focused = on;
    if (!on) {
      if (_inside) {
        _app.tell('leave');
        await _app.surface?.focus(on: false);
      }
      _inside = false;
      return _app.surfaces.plan();
    }
    if (_inside) return;
    _inside = true;
    final back = HardwareKeyboard.instance.isShiftPressed;
    _app.surfaces.plan();
    await _app.ready();
    if (!mounted || !_focus.hasFocus) return;
    await _app.surface?.focus(on: true);
    if (_pressed case final at?) {
      _pressed = null;
      return _app.tell('press', {'x': at.dx, 'y': at.dy});
    }
    _app.tell('enter', {'back': back});
  }

  void _press(PointerDownEvent event) {
    _pressed = event.localPosition;
    _focus.hasFocus ? unawaited(_focused(true)) : _focus.requestFocus();
  }

  @override
  void dispose() {
    _scroll?.removeListener(_app.surfaces.scrolled);
    _app
      ..removeListener(_changed)
      ..sight = (() => null)
      ..place = (() => null)
      ..heard = null;
    _scroll?.removeListener(_moved);
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _focus,
    onFocusChange: (on) => unawaited(_focused(on)),
    onKeyEvent: (_, event) =>
        _inside && (_app.surface?.key(event) ?? false) ? .handled : .ignored,
    child: SizedBox(
      height: widget.height ?? _app.height ?? _app.surfaces.guess,
      child: LayoutBuilder(
        builder: (context, size) {
          if (_app.width != size.maxWidth || _app.around.isEmpty) {
            _app
              ..width = size.maxWidth
              ..around = widget.around
              ..surface?.size(size.biggest);
            _app.surfaces.plan();
          }
          return Stack(
            fit: .expand,
            children: [
              if (_app.showsLive)
                if (!Platform.isMacOS && size.maxHeight > 2048)
                  Positioned(top: _slice, left: 0, right: 0, height: 2048, child: ExcludeFocus(child: _app.surface!.view()))
                else ExcludeFocus(child: _app.surface!.view()),
              if (_app.picture case final still? when _app.showsPicture)
                Listener(
                  onPointerDown: _press,
                  behavior: .opaque,
                  child: Semantics(
                    label: widget.name,
                    image: true,
                    child: CustomPaint(painter: _Still(still, context)),
                  ),
                ),
            ],
          );
        },
      ),
    ),
  );
}

class const _Still(final ui.Image image, final BuildContext place)
    extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final scale = MediaQuery.devicePixelRatioOf(place);
    final at = (place.findRenderObject()! as RenderBox).localToGlobal(.zero);
    double even(double value) => (value * scale).round() / scale - value;
    canvas.drawImageRect(
      image,
      .fromLTWH(0, 0, image.width * 1.0, image.height * 1.0),
      Offset(even(at.dx), even(at.dy)) & size,
      Paint(),
    );
  }

  @override
  bool shouldRepaint(_Still old) => true;
}
