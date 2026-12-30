import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_filter.dart';
import 'css_shaders.dart';
import 'css_upright.dart';
import 'css_value.dart';

final class GlassLayer(final List<Object?> filters, final Rect bounds)
    extends ContainerLayer {
  @override
  bool get alwaysNeedsAddToScene => true;

  List<ContainerLayer> get _chain => [
    for (ContainerLayer? up = this; up != null; up = up.parent) up,
  ];

  static bool _moved(List<ContainerLayer> chain) => chain
      .skipWhile(
        (layer) =>
            layer is! ColorFilterLayer &&
            layer is! ImageFilterLayer &&
            layer is! OpacityLayer,
      )
      .any(
        (layer) =>
            layer is ClipRectLayer ||
            layer is ClipRRectLayer ||
            layer is ClipPathLayer,
      );

  static Matrix4 _placeIn(List<ContainerLayer> chain) {
    final matrix = Matrix4.identity();
    for (var at = chain.length - 1; at > 0; at--) {
      chain[at].applyTransform(chain[at - 1], matrix);
    }
    return matrix;
  }

  double get _reach => filters.fold(0, (most, filter) {
    final [name, amount, ...] = filter! as List<Object?>;
    return name == 'blur' ? most + 4 * blurOf(number(amount)) : most;
  });

  @override
  void addToScene(ui.SceneBuilder builder) {
    final chain = _chain;
    final place = _placeIn(chain);
    final space = Upright(place.storage);
    if (space.undo case final undo?) builder.pushTransform(undo.storage);
    engineLayer = builder.pushBackdropFilter(
      imageFilter(
        filters,
        space,
        first: _reach > 0 && !_moved(chain)
            ? CssShaders.mirror(bounds, place, _reach)
            : null,
      )!,
      oldLayer: engineLayer as ui.BackdropFilterEngineLayer?,
    );
    addChildrenToScene(builder);
    builder.pop();
    if (space.undo != null) builder.pop();
  }
}
