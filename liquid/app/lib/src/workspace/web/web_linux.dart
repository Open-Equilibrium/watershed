import 'dart:ffi' hide Size;
import 'dart:typed_data';

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/glass.dart';
import '../../theme/theme.dart';

const _channel = MethodChannel('liquid/web');
final _runner = DynamicLibrary.process();
final _hold = _runner.providesSymbol('liquid_web_hold')
    ? _runner.lookupFunction<Void Function(), void Function()>(
        'liquid_web_hold',
      )
    : null;

class const LinuxWebView(final int id, {super.key})
    extends LeafRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _Area(id, View.of(context).viewId, context.ws.card);

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) {
    (renderObject as _Area).color = context.ws.card;
  }
}

Int32List _box(Rect rect) => .fromList([
  (rect.left + 0.5).floor(),
  (rect.top + 0.5).floor(),
  rect.width.round(),
  rect.height.round(),
]);

class _Area(final int id, final int view, var Color color) extends RenderBox {
  (Rect, Rect, bool, Color)? _sent;
  VoidCallback? _stop;

  @override
  bool get sizedByParent => true;

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.biggest;

  @override
  bool hitTestSelf(Offset position) => true;

  @override
  void paint(PaintingContext context, Offset offset) {
    context.canvas.drawRect(offset & size, Paint()..blendMode = .clear);
    _stop?.call();
    _stop = context.addCompositionCallback((layer) {
      if (layer.attached) {
        _place();
      } else {
        final stop = _stop;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (_stop == stop && !layer.attached) {
            _send(Rect.zero, Rect.zero, false);
          }
        });
      }
    });
  }

  @override
  void detach() {
    _stop?.call();
    _stop = null;
    _sent = null;
    _send(Rect.zero, Rect.zero, false);
    super.detach();
  }

  void _place() {
    final page = MatrixUtils.transformRect(
      getTransformTo(null),
      Offset.zero & size,
    );
    var hole = page;
    RenderObject child = this;
    for (var above = parent; above != null; above = above.parent) {
      final clip = above.describeApproximatePaintClip(child);
      if (clip != null) {
        hole = hole.intersect(
          MatrixUtils.transformRect(above.getTransformTo(null), clip),
        );
      }
      if (!above.paintsChild(child)) hole = Rect.zero;
      child = above;
    }
    if (!page.isFinite || hole.isEmpty || !hole.isFinite) {
      return _send(Rect.zero, Rect.zero, false);
    }
    final hit = HitTestResult();
    WidgetsBinding.instance.hitTestInView(hit, hole.center, view);
    final covered =
        !hit.path.any((entry) => entry.target == this) ||
        WebCover.overlaps(hole);
    _send(page, hole, covered);
  }

  void _send(Rect page, Rect hole, bool covered) {
    final next = (page, hole, covered, color);
    if (_sent == next) return;
    _sent = next;
    _hold?.call();
    _channel.invokeMethod<void>('place', {
      'id': id,
      'page': _box(page),
      'hole': _box(hole),
      'covered': covered,
      'color': color.toARGB32(),
    });
  }
}
