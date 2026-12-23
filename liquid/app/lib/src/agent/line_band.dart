import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

class const LineBand({
  super.key,
  required final double top,
  final double? bottom,
  final bool shaded = false,
  super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  RenderLineBand createRenderObject(BuildContext context) =>
      RenderLineBand(top, bottom);

  @override
  void updateRenderObject(BuildContext context, RenderLineBand renderObject) =>
      renderObject.show(top, bottom);
}

class RenderLineBand(var double _top, var double? _bottom)
    extends RenderProxyBox {
  final _clip = LayerHandle<ClipRectLayer>();

  void show(double top, double? bottom) {
    if (top == _top && bottom == _bottom) return;
    _top = top;
    _bottom = bottom;
    markNeedsLayout();
  }

  RenderEditable? get editable {
    RenderEditable? found;
    void visit(RenderObject child) {
      if (child is RenderEditable) found = child;
      if (found == null) child.visitChildren(visit);
    }

    visitChildren(visit);
    return found;
  }

  bool get _whole => _top == 0 && _bottom == null;

  Size _band(Size child) =>
      Size(child.width, ((_bottom ?? child.height) - _top).clamp(0, 1e9));

  @override
  void performLayout() {
    final child = this.child!
      ..layout(constraints.copyWith(minHeight: 0), parentUsesSize: true);
    size = constraints.constrain(_band(child.size));
  }

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.constrain(
    _band(child!.getDryLayout(constraints.copyWith(minHeight: 0))),
  );

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      result.addWithPaintOffset(
        offset: Offset(0, -_top),
        position: position,
        hitTest: (result, at) => child!.hitTest(result, position: at),
      );

  @override
  void applyPaintTransform(RenderObject child, Matrix4 transform) =>
      transform.translateByDouble(0, -_top, 0, 1);

  @override
  Rect? describeApproximatePaintClip(RenderObject child) =>
      _whole ? null : Offset.zero & size;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_whole) {
      _clip.layer = null;
      return super.paint(context, offset);
    }
    _clip.layer = context.pushClipRect(
      needsCompositing,
      offset,
      Offset.zero & size,
      (context, offset) => super.paint(context, offset - Offset(0, _top)),
      oldLayer: _clip.layer,
    );
  }

  @override
  void showOnScreen({
    RenderObject? descendant,
    Rect? rect,
    Duration duration = .zero,
    Curve curve = Curves.ease,
  }) {
    if (descendant != null && rect != null) {
      final shown = MatrixUtils.transformRect(
        descendant.getTransformTo(this),
        rect,
      );
      if (shown.bottom <= 0 || shown.top >= size.height) return;
    }
    super.showOnScreen(
      descendant: descendant,
      rect: rect,
      duration: duration,
      curve: curve,
    );
  }

  @override
  void dispose() {
    _clip.layer = null;
    super.dispose();
  }
}
