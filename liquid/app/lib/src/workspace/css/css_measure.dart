import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_beside.dart';
import 'css_box.dart';
import 'css_columns.dart';
import 'css_control.dart';
import 'css_fitting.dart';
import 'css_flow.dart';
import 'css_ink.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_marker.dart';
import 'css_replaced.dart';
import 'css_shape.dart';
import 'css_spots.dart';
import 'css_value.dart';

final class BoxMeasure implements LayoutHost {
  BoxMeasure(this.ink);

  final AppInk ink;
  late final shaper = TextShaper(ink);
  Size Function(Box box, double width)? widget;

  @override
  Natural? natural(Box box) => box.tag == markerTag
      ? (width: symbolWidth(box.style, shaper), height: 0, ratio: null)
      : naturalOf(box, ink.images);

  TextFlow _flow(Box box, [double? basis]) {
    if (box.flow case final flow? when basis == null || flow.basis == basis) {
      return flow;
    }
    final height = basis ?? maxContent;
    return box.flow = TextFlow(
      box,
      shaper,
      (width) => _Around(this, width, height),
      height,
    );
  }

  @override
  Measured measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
    double basis,
    List<Band>? around,
  ) {
    if (controlOf(box) case final control?) {
      final (usual, baseline) = controlSize(box, control, shaper);
      final size = fittedSize(box, shaper, knownWidth, width) ?? usual;
      return (
        width: knownWidth >= 0 ? knownWidth : size.width,
        height: size.height,
        baseline: baseline,
        reach: 0,
        floats: const [],
      );
    }
    if (box.tag == columnsTag) {
      final room = knownWidth >= 0 ? knownWidth : width;
      final tall = knownHeight >= 0 ? knownHeight : basis;
      final size = layColumns(box, this, room, tall >= 0 ? tall : null);
      return (
        width: size.width,
        height: size.height,
        baseline: -1,
        reach: box.content.width,
        floats: const [],
      );
    }
    if (!box.isText) return _widget(box, knownWidth, knownHeight, width);
    final flow = _flow(box, basis);
    final made = knownWidth >= 0
        ? knownWidth
        : width == minContent
        ? flow.narrowest
        : width >= 0
        ? math.max(flow.narrowest, math.min(flow.widest, width))
        : flow.widest;
    if (around != null) flow.around = around;
    final lines = flow.at(made);
    return (
      width: made,
      height: knownHeight >= 0 ? knownHeight : lines.height,
      baseline: lines.first,
      reach: lines.reach(made, back: box.parent!.style.rtl),
      floats: lines.floats,
    );
  }

  @override
  void settle(Box box) {
    if (box.tag == columnsTag) {
      layColumns(box, this, box.size.width, box.size.height);
      return;
    }
    box.lines = _flow(box).at(box.size.width);
    stage(box);
  }

  @override
  void stage(Box box) {
    final width = box.size.width;
    final flow = _flow(box);
    final lines = box.lines!;
    final around = _Around(this, width, flow.basis);
    final pieces = box.pieces!;
    final bounds = Map<Box, Rect>.identity();
    lead(box, Size(width, flow.basis));
    for (final part in lines.parts) {
      switch (part) {
        case AtomicPart(:final rect):
          final inner = pieces[part.piece].host;
          around.atomic(inner);
          inner
            ..anchor = box
            ..pos = rect.topLeft;
        case BoxPart(:final rect):
          final inner = pieces[part.piece].host;
          bounds[inner] = switch (bounds[inner]) {
            final held? => held.expandToInclude(rect),
            null when pieces[part.piece].edge => rect,
            null => continued(inner, box, rect),
          };
        case TextPart() || SpotPart():
          break;
      }
    }
    for (final MapEntry(key: inner, value: rect) in bounds.entries) {
      final (margin: _, :border, :padding) = around.sides(inner);
      inner
        ..anchor = box
        ..pos = rect.topLeft
        ..size = rect.size
        ..border = border
        ..padding = padding;
    }
    placeHeld(box, this);
    placeSpots(box);
  }

  Measured _widget(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
  ) {
    final room = widgetRoom(box, knownWidth, width);
    final size = widget?.call(box, room) ?? Size(room, 24 * box.style.zoom);
    return (
      width: knownWidth >= 0 ? knownWidth : size.width,
      height: knownHeight >= 0 ? knownHeight : size.height,
      baseline: -1,
      reach: 0,
      floats: const [],
    );
  }
}

final class _Around implements InlineHost {
  _Around(this.measure, this.width, this.height);

  final BoxMeasure measure;
  final double width;
  final double height;

  double get _basis => math.max(0, width);

  EdgeInsets _edges(Box box, String prefix) {
    double side(String name) => resolve(box.style.map['$prefix-$name'], _basis);
    return EdgeInsets.fromLTRB(
      side('left'),
      side('top'),
      side('right'),
      side('bottom'),
    );
  }

  @override
  Sides sides(Box box) {
    final [left, top, right, bottom] = box.style.borderWidths;
    return (
      margin: _edges(box, 'margin'),
      border: EdgeInsets.fromLTRB(left, top, right, bottom),
      padding: _edges(box, 'padding'),
    );
  }

  @override
  Atomic atomic(Box box) {
    final margin = _edges(box, 'margin');
    final layout = box.layout ??= BoxLayout(box, measure);
    final size = layout.compute(
      width,
      height >= 0 ? height : maxContent,
      fit: true,
    );
    final full = margin.inflateSize(size);
    final rise =
        baselineOf(box, measure.shaper, last: true) ??
        size.height + margin.bottom;
    return (size: full, rise: margin.top + rise, margin: margin);
  }
}

double? baselineOf(Box box, TextShaper shaper, {required bool last}) {
  if (box.isText) {
    final lines = box.lines;
    return last ? lines?.last : lines?.first;
  }
  final control = controlOf(box);
  if (control != null && control != Control.push && control != Control.moment) {
    return controlBaseline(box, control, shaper);
  }
  if (box.grid case final grid? when grid.rows.isNotEmpty) {
    final row = grid.rows.first;
    final rises = [
      for (final cell in row.children)
        if ((cell.tabled?['cell'] as List?)?.last == 'baseline')
          if (baselineOf(cell, shaper, last: false) case final rise?)
            cell.pos.dy + rise,
    ];
    final down = rises.isEmpty ? row.size.height : rises.reduce(math.max);
    return row.parent!.pos.dy + row.pos.dy + down;
  }
  final display = box.style.display;
  final lined = display.endsWith('flex') || display.endsWith('grid');
  if (last && box.style.scrolls && !lined && control == null) return null;
  final inside = box.children.where(_flows);
  if (lined) {
    final aligned = inside.where(
      (child) =>
          _aligned(child) == 'baseline' &&
          child.pos.dy < inside.first.pos.dy + inside.first.size.height,
    );
    final item = aligned.firstOrNull ?? inside.firstOrNull;
    if (item == null) return null;
    return item.pos.dy +
        (baselineOf(item, shaper, last: false) ?? item.size.height);
  }
  for (final child in last ? inside.toList().reversed : inside) {
    final inner = baselineOf(child, shaper, last: last);
    if (inner != null) return child.pos.dy + inner;
  }
  if (control != null) return controlBaseline(box, control, shaper);
  return null;
}

bool _flows(Box box) =>
    !box.shape &&
    box.style.position != 'absolute' &&
    box.style.position != 'fixed' &&
    box.style.display != 'none';

String _aligned(Box item) {
  final own = item.style.str('align-self', 'auto');
  return own == 'auto'
      ? item.parent?.style.str('align-items', 'normal') ?? 'normal'
      : own;
}
