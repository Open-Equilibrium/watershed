import 'dart:math' as math;

import 'package:flutter/foundation.dart' show precisionErrorTolerance;
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

class HeldList.builder({
  super.key,
  required ScrollController super.controller,
  required final VoidCallback onMetrics,
  super.padding,
  required ChildIndexGetter super.findChildIndexCallback,
  required super.itemBuilder,
  required super.itemCount,
}) extends ListView {
  this : super.builder(reverse: true, shrinkWrap: true);

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: (_) {
          onMetrics();
          return false;
        },
        child: super.build(context),
      );

  @override
  Widget buildChildLayout(BuildContext context) =>
      _HeldSliverList(controller: controller!, delegate: childrenDelegate);
}

class const _HeldSliverList({
  required final ScrollController controller,
  required super.delegate,
}) extends SliverList {
  @override
  RenderSliverList createRenderObject(BuildContext context) =>
      _RenderHeldSliverList(
        controller: controller,
        childManager: context as SliverMultiBoxAdaptorElement,
      );
}

class _RenderHeldSliverList({
  required final ScrollController controller,
  required super.childManager,
}) extends RenderSliverList {
  var _tops = <RenderBox, double>{};

  Map<RenderBox, double> _laidOutTops() => {
    for (var row = firstChild; row != null; row = childAfter(row))
      row: childScrollOffset(row)! + row.size.height,
  };

  @override
  void performLayout() {
    super.performLayout();
    final corrected = geometry!.scrollOffsetCorrection;
    if (corrected != null) {
      _tops = _tops.map((row, top) => MapEntry(row, top + corrected));
      return;
    }
    final before = _tops;
    _tops = _laidOutTops();
    final offset = controller.offset;
    if (offset <= 1) return;
    final viewTop = constraints.scrollOffset + constraints.remainingPaintExtent;
    final kept = before.keys.where(_tops.containsKey);
    if (kept.isEmpty) return;
    final held = kept.firstWhere(
      (row) => before[row]! >= viewTop,
      orElse: () => kept.last,
    );
    final correction = math.max(_tops[held]! - before[held]!, -offset);
    if (correction.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(scrollOffsetCorrection: correction);
    }
  }
}
