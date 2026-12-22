import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';

import 'css_filter.dart';
import 'css_shaders.dart';
import 'css_upright.dart';
import 'css_value.dart';

final class GlassLayer extends ContainerLayer {
  GlassLayer(this.filters, this.bounds);

  final List<Object?> filters;
  final Rect bounds;

  @override
  bool get alwaysNeedsAddToScene => true;

  Matrix4 get _place {
    final chain = <ContainerLayer>[this];
    for (var up = parent; up != null; up = up.parent) {
      chain.add(up);
    }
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
    final place = _place;
    final space = Upright(place.storage);
    if (space.undo case final undo?) builder.pushTransform(undo.storage);
    engineLayer = builder.pushBackdropFilter(
      imageFilter(
        filters,
        space,
        first: _reach > 0 ? CssShaders.mirror(bounds, place, _reach) : null,
      )!,
      oldLayer: engineLayer as ui.BackdropFilterEngineLayer?,
    );
    addChildrenToScene(builder);
    builder.pop();
    if (space.undo != null) builder.pop();
  }
}
