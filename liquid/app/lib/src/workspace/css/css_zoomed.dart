import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

class Zoomed extends SingleChildRenderObjectWidget {
  const Zoomed({super.key, required this.by, required super.child});

  final double by;

  @override
  RenderZoomed createRenderObject(BuildContext context) => RenderZoomed(by);

  @override
  void updateRenderObject(BuildContext context, RenderZoomed renderObject) =>
      renderObject.by = by;
}

class RenderZoomed extends RenderProxyBox {
  RenderZoomed(this._by);

  double _by;
  final _layer = LayerHandle<TransformLayer>();

  set by(double value) {
    if (value == _by) return;
    _by = value;
    markNeedsLayout();
  }

  Matrix4 get _matrix => Matrix4.diagonal3Values(_by, _by, 1);

  @override
  void performLayout() {
    child!.layout(constraints / _by, parentUsesSize: true);
    size = constraints.constrain(child!.size * _by);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_by == 1) {
      _layer.layer = null;
      return super.paint(context, offset);
    }
    _layer.layer = context.pushTransform(
      needsCompositing,
      offset,
      _matrix,
      super.paint,
      oldLayer: _layer.layer,
    );
  }

  @override
  void dispose() {
    _layer.layer = null;
    super.dispose();
  }

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) =>
      transform.scaleByDouble(_by, _by, 1, 1);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      result.addWithPaintTransform(
        transform: _matrix,
        position: position,
        hitTest: (result, position) =>
            super.hitTestChildren(result, position: position),
      );
}
