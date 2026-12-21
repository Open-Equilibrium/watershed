import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_filter.dart';

final class GlassLayer extends ContainerLayer {
  GlassLayer(this.filters, this.bounds);

  final List<Object?> filters;
  final Rect bounds;

  @override
  bool get alwaysNeedsAddToScene => true;

  Offset get _away {
    final chain = <ContainerLayer>[this];
    for (var up = parent; up != null; up = up.parent) {
      chain.add(up);
    }
    final matrix = Matrix4.identity();
    for (var at = chain.length - 1; at > 0; at--) {
      chain[at].applyTransform(chain[at - 1], matrix);
    }
    final from = MatrixUtils.transformPoint(matrix, Offset.zero);
    matrix.setTranslationRaw(0, 0, 0);
    if (matrix.invert() == 0) return Offset.zero;
    return MatrixUtils.transformPoint(matrix, from);
  }

  @override
  void addToScene(ui.SceneBuilder builder) {
    engineLayer = builder.pushBackdropFilter(
      imageFilter(filters, within: bounds.shift(_away))!,
      oldLayer: engineLayer as ui.BackdropFilterEngineLayer?,
    );
    addChildrenToScene(builder);
    builder.pop();
  }
}
