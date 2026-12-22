import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'line_heights.dart';

class LineList extends SliverMultiBoxAdaptorWidget {
  const LineList({
    super.key,
    required super.delegate,
    required this.heights,
    required this.resized,
  });

  final LineHeights heights;
  final ValueChanged<double> resized;

  @override
  RenderLineList createRenderObject(BuildContext context) => RenderLineList(
    childManager: context as SliverMultiBoxAdaptorElement,
    heights: heights,
    resized: resized,
  );

  @override
  void updateRenderObject(BuildContext context, RenderLineList renderObject) =>
      renderObject.refresh();
}

class RenderLineList extends RenderSliverMultiBoxAdaptor {
  RenderLineList({
    required super.childManager,
    required this.heights,
    required this.resized,
  });

  final LineHeights heights;
  final ValueChanged<double> resized;
  double? _width;
  var _resets = -1;

  void refresh() {
    if (_resets != heights.resets) markNeedsLayout();
  }

  void _place(RenderBox child, int line) =>
      (child.parentData! as SliverMultiBoxAdaptorParentData).layoutOffset =
          heights.top(line);

  @override
  void performLayout() {
    final constraints = this.constraints;
    if (_width != constraints.crossAxisExtent) {
      _width = constraints.crossAxisExtent;
      resized(constraints.crossAxisExtent);
    }
    _resets = heights.resets;
    childManager
      ..didStartLayout()
      ..setDidUnderflow(false);
    final from = constraints.scrollOffset + constraints.cacheOrigin;
    final until = from + constraints.remainingCacheExtent;
    final anchor = heights.at(constraints.scrollOffset);
    final held = heights.top(anchor);
    final box = constraints.asBoxConstraints();

    var first = 0;
    var last = 0;
    for (var changed = true; changed;) {
      changed = false;
      first = heights.at(from);
      last = until.isFinite ? heights.at(until) : heights.count - 1;
      if (firstChild != null) {
        collectGarbage(
          calculateLeadingGarbage(firstIndex: first),
          calculateTrailingGarbage(lastIndex: last),
        );
      }
      if (firstChild == null &&
          !addInitialChild(index: first, layoutOffset: heights.top(first))) {
        geometry = SliverGeometry.zero;
        childManager.didFinishLayout();
        return;
      }
      void lay(RenderBox child, int line) {
        child.layout(box, parentUsesSize: true);
        if (heights.measure(line, child.size.height)) changed = true;
      }

      for (var line = indexOf(firstChild!) - 1; line >= first; line--) {
        final child = insertAndLayoutLeadingChild(box, parentUsesSize: true);
        if (child == null) break;
        lay(child, line);
      }
      var child = firstChild!;
      lay(child, indexOf(child));
      for (var line = indexOf(child) + 1; line <= last; line++) {
        var next = childAfter(child);
        if (next == null || indexOf(next) != line) {
          next = insertAndLayoutChild(box, after: child, parentUsesSize: true);
          if (next == null) break;
        }
        lay(next, line);
        child = next;
      }
    }
    for (
      RenderBox? child = firstChild;
      child != null;
      child = childAfter(child)
    ) {
      _place(child, indexOf(child));
    }

    final moved = heights.top(anchor) - held;
    if (moved.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(scrollOffsetCorrection: moved);
      childManager.didFinishLayout();
      return;
    }
    final start = heights.top(first);
    final end = heights.top(last + 1);
    final total = heights.total;
    geometry = SliverGeometry(
      scrollExtent: total,
      paintExtent: calculatePaintOffset(constraints, from: start, to: end),
      cacheExtent: calculateCacheOffset(constraints, from: start, to: end),
      maxPaintExtent: max(total, 0),
      hasVisualOverflow:
          end > constraints.scrollOffset + constraints.remainingPaintExtent ||
          constraints.scrollOffset > 0,
    );
    if (last == heights.count - 1) childManager.setDidUnderflow(true);
    childManager.didFinishLayout();
  }
}

class LineSolid extends SingleChildRenderObjectWidget {
  const LineSolid({super.key, required super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderSolid();
}

class _RenderSolid extends RenderProxyBox {
  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) {
    if (!super.hitTest(result, position: position)) return false;
    _RenderThrough._solid = true;
    return true;
  }

  @override
  bool hitTestSelf(Offset position) => true;
}

class LineThrough extends SingleChildRenderObjectWidget {
  const LineThrough({super.key, required super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderThrough();
}

class _RenderThrough extends RenderProxyBox {
  static var _solid = false;

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) {
    _solid = false;
    super.hitTest(result, position: position);
    return _solid;
  }
}
