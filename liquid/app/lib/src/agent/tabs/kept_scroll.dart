import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

@immutable
class ScrollPlace {
  const ScrollPlace(this.pixels, {this.row, this.lead = 0});

  final double pixels;
  final int? row;
  final double lead;
}

class KeptScroll {
  static const _frames = 120;
  static const _steady = 5;

  var _run = 0;

  var _busy = false;

  bool get busy => _busy;

  void stop() {
    _run++;
    _busy = false;
  }

  static ScrollPlace? of(BuildContext? surface, {required bool fromEnd}) {
    final found = _find(surface, fromEnd: fromEnd);
    if (found == null || !found.position.hasContentDimensions) return null;
    final pixels = found.position.pixels;
    if (pixels <= 1) return null;
    final rows = fromEnd ? _rowsOf(found.context) : null;
    if (rows == null) return ScrollPlace(pixels);
    final list = rows.renderObject;
    final middle = pixels + found.position.viewportDimension / 2;
    RenderBox? held;
    for (
      var row = list.firstChild;
      row != null && (held == null || list.childScrollOffset(row)! <= middle);
      row = list.childAfter(row)
    ) {
      held = row;
    }
    return held == null
        ? ScrollPlace(pixels)
        : ScrollPlace(
            pixels,
            row: rows.childCount - 1 - list.indexOf(held),
            lead: list.childScrollOffset(held)! - pixels,
          );
  }

  void restore(
    ScrollPlace place,
    BuildContext? Function() surface, {
    required bool fromEnd,
  }) {
    final run = ++_run;
    _busy = true;
    var steady = 0;
    void settle(int frame) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (run != _run) return;
        final found = _find(surface(), fromEnd: fromEnd);
        if (found != null && found.position.hasContentDimensions) {
          steady = _reach(found, place) ? steady + 1 : 0;
        }
        if (steady < _steady && frame < _frames) return settle(frame + 1);
        _busy = false;
      });
      WidgetsBinding.instance.scheduleFrame();
    }

    settle(0);
  }

  static bool _reach(ScrollableState found, ScrollPlace place) {
    final position = found.position;
    final wanted = switch (place.row) {
      final row? => _offsetOf(found, row, place),
      null => place.pixels,
    };
    if (wanted == null) return false;
    final to = wanted.clamp(0.0, position.maxScrollExtent).toDouble();
    if ((to - position.pixels).abs() <= 1) return to >= wanted - 1;
    position.jumpTo(to);
    return false;
  }

  static double? _offsetOf(ScrollableState found, int row, ScrollPlace place) {
    final rows = _rowsOf(found.context);
    final list = rows?.renderObject;
    if (rows == null || list?.firstChild == null) return null;
    final index = rows.childCount - 1 - row;
    if (index < 0) return null;
    for (
      var child = list!.firstChild;
      child != null;
      child = list.childAfter(child)
    ) {
      if (list.indexOf(child) == index) {
        return list.childScrollOffset(child)! - place.lead;
      }
    }
    final position = found.position;
    return index > list.indexOf(list.lastChild!)
        ? position.pixels + position.viewportDimension
        : position.pixels - position.viewportDimension;
  }

  static ScrollableState? _find(
    BuildContext? surface, {
    required bool fromEnd,
  }) {
    ScrollableState? largest;
    var size = 0.0;
    void visit(Element element) {
      if (element case StatefulElement(state: final ScrollableState state)
          when state.axisDirection ==
              (fromEnd ? AxisDirection.up : AxisDirection.down)) {
        if (state.context.findRenderObject() case final RenderBox box
            when box.hasSize && state.position.hasPixels) {
          final area = box.size.width * box.size.height;
          if (area > size) {
            size = area;
            largest = state;
          }
        }
        return;
      }
      element.visitChildElements(visit);
    }

    if (surface != null && surface.mounted) surface.visitChildElements(visit);
    return largest;
  }

  static ({RenderSliverMultiBoxAdaptor renderObject, int childCount})? _rowsOf(
    BuildContext scrollable,
  ) {
    ({RenderSliverMultiBoxAdaptor renderObject, int childCount})? rows;
    void visit(Element element) {
      if (rows != null) return;
      if (element is SliverMultiBoxAdaptorElement) {
        rows = (
          renderObject: element.renderObject,
          childCount: element.childCount,
        );
        return;
      }
      element.visitChildElements(visit);
    }

    scrollable.visitChildElements(visit);
    return rows;
  }
}
