import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_beside.dart';
import 'css_box.dart';
import 'css_columns.dart';
import 'css_control.dart';
import 'css_crossed.dart';
import 'css_fitting.dart';
import 'css_flow.dart';
import 'css_ink.dart';
import 'css_kinds.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_marker.dart';
import 'css_replaced.dart';
import 'css_ruby.dart';
import 'css_shape.dart';
import 'css_spots.dart';
import 'css_value.dart';

final class BoxMeasure(final AppInk ink) implements LayoutHost {
  @override
  double view = 0;
  late final shaper = TextShaper(ink);
  Size Function(Box box, double width)? widget;

  @override
  Natural? natural(Box box) => box.tag == markerTag
      ? (width: symbolWidth(box.style, shaper), height: 0, ratio: null)
      : naturalOf(box, ink.images);

  TextFlow _flow(Box box, [double? basis]) {
    final height = box.basis = basis ?? box.basis ?? maxContent;
    if (box.flow case final flow? when flow.shaper == shaper) {
      return flow..basis = height;
    }
    return box.flow = TextFlow(
      box,
      shaper,
      (width) => _Around(
        this,
        width,
        box.basis!,
        standing: box.layout?.standing ?? false,
      ),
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
    List<Band>? around, {
    bool widthOnly = false,
  }) {
    if (box.crosses) {
      return measureCrossed(
        box,
        this,
        knownWidth: knownWidth,
        knownHeight: knownHeight,
        height: height,
      );
    }
    if (controlOf(box) case final control?) {
      final (usual, baseline) = controlSize(box, control, shaper);
      final size = fittedSize(box, shaper, knownWidth, width) ?? usual;
      return (
        width: knownWidth >= 0 ? knownWidth : size.width,
        height: size.height,
        baseline: baseline,
        reach: 0,
        deep: 0,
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
        deep: 0,
        floats: const [],
      );
    }
    if (!box.isText) return _widget(box, knownWidth, knownHeight, width);
    final flow = _flow(box, basis);
    if (widthOnly &&
        knownWidth < 0 &&
        width == minContent &&
        around == null &&
        !(box.layout?.standing ?? false) &&
        flow.postpones) {
      return (
        width: flow.postponed(),
        height: -1,
        baseline: -1,
        reach: 0,
        deep: 0,
        floats: const [],
      );
    }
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
      baseline: lines.first ?? -1,
      reach: lines.reach(made, back: box.parent!.style.rtl),
      deep: lines.deep == 0 ? 0 : lines.deep + _below(box.parent!, made),
      floats: lines.floats,
    );
  }

  @override
  void settle(Box box) {
    if (!box.isText && box.chain.any((up) => up.style.hidden)) {
      return box.children.forEach(_Around._nothing);
    }
    if (box.tag == columnsTag) {
      layColumns(box, this, box.size.width, box.size.height);
      return;
    }
    if (box.crosses) return settleCrossed(box, this);
    final Size(:width, :height) = box.size;
    box.lines = _flow(box).at(box.layout!.standing ? height : width);
    stage(box);
  }

  @override
  void stage(Box box) {
    final Size(:width, :height) = box.size;
    final standing = box.layout!.standing;
    final flow = _flow(box);
    final lines = box.lines!;
    final around = _Around(
      this,
      standing ? height : width,
      flow.basis,
      standing: standing,
    );
    final pieces = box.drawn;
    final bounds = Map<Box, Rect>.identity();
    for (final (parts, gone) in [(lines.gone, true), (lines.parts, false)]) {
      for (final part in parts) {
        if (part is BoxPart || part is AtomicPart) {
          pieces[part.piece].host.gone = gone;
        }
      }
    }
    lead(
      box,
      standing ? Size(flow.basis, height) : Size(width, flow.basis),
      standing: standing,
    );
    for (final part in lines.placed) {
      part.stood = standing ? stoodIn(width, part.rect) : null;
      final rect = part.place;
      switch (part) {
        case AtomicPart(:final lift, :final ruby):
          final inner = pieces[part.piece].host;
          around.atomic(inner);
          if (lift > 0) lifted(inner, ruby!, lift, standing: standing);
          inner
            ..anchor = box
            ..pos = rect.topLeft;
        case BoxPart():
          final inner = pieces[part.piece].host;
          bounds[inner] = switch (bounds[inner]) {
            final held? => united(held, rect),
            null when pieces[part.piece].edge => rect,
            null => continued(inner, box, rect),
          };
        case TextPart() || SpotPart():
          break;
      }
    }
    for (final MapEntry(key: inner, value: rect) in bounds.entries) {
      final (margin: _, :border, :padding) = around.upright(inner);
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

  double _below(Box around, double width) =>
      around.style.clipsX || around.style.clipsY
      ? resolve(around.style.map['padding-bottom'], width)
      : 0;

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
      deep: 0,
      floats: const [],
    );
  }
}

final class _Around(
  final BoxMeasure measure,
  final double width,
  final double height, {
  required final bool standing,
}) implements InlineHost {
  double get _basis => math.max(0, width);

  EdgeInsets _edges(Box box, String prefix) {
    double side(String name) => resolve(box.style.map['$prefix-$name'], _basis);
    return .fromLTRB(side('left'), side('top'), side('right'), side('bottom'));
  }

  @override
  Sides sides(Box box) {
    final sides = upright(box);
    if (!standing) return sides;
    final (:margin, :border, :padding) = sides;
    return (margin: laid(margin), border: laid(border), padding: laid(padding));
  }

  Sides upright(Box box) {
    if (box.hidden) return (margin: .zero, border: .zero, padding: .zero);
    final [left, top, right, bottom] = box.style.borderWidths;
    return (
      margin: _edges(box, 'margin'),
      border: .fromLTRB(left, top, right, bottom),
      padding: _edges(box, 'padding'),
    );
  }

  static Atomic _nothing(Box box) {
    for (final inner in box.all) {
      inner
        ..unlay()
        ..anchor = null
        ..pos = .zero
        ..size = .zero
        ..content = .zero
        ..border = .zero
        ..padding = .zero;
    }
    return (size: .zero, rise: 0, margin: .zero, ruby: null);
  }

  @override
  Atomic atomic(Box box) {
    if (box.hidden) return _nothing(box);
    final (:margin, border: _, padding: _) = sides(box);
    final layout = box.layout ??= BoxLayout(box, measure, standing: standing);
    final size = layout.compute(
      width,
      height >= 0 ? height : maxContent,
      fit: true,
    );
    if (isRuby(box)) {
      final ruby = arrangeRuby(
        box,
        measure.shaper,
        (part) =>
            baselineOf(part, measure.shaper, last: true, standing: standing),
        standing: standing,
      );
      final size = standing ? box.size.flipped : box.size;
      return (size: size, rise: ruby.rise, margin: .zero, ruby: ruby);
    }
    final full = margin.inflateSize(size);
    final found = baselineOf(
      box,
      measure.shaper,
      last: true,
      standing: standing,
    );
    final rise = found == null
        ? (standing ? full.height / 2 : full.height)
        : margin.top + found;
    return (size: full, rise: rise, margin: margin, ruby: null);
  }
}

double? baselineOf(
  Box box,
  TextShaper shaper, {
  required bool last,
  bool standing = false,
}) {
  double down(Box child) => standing
      ? box.size.width - child.pos.dx - child.size.width
      : child.pos.dy;
  double tall(Box child) => standing ? child.size.width : child.size.height;
  if (box.crosses) {
    return controlOf(box) == .push ? box.contentRect.bottom : null;
  }
  if (box.style.map['baseline'] == 'none') return null;
  if (box.isText) {
    final lines = box.lines;
    return last ? lines?.last : lines?.first;
  }
  if (isEditable(box)) {
    final line = shaper.lineHeight(box.style);
    final top = last ? box.size.height - line : 0;
    return top + textBaseline(line, shaper.strut(box.style));
  }
  final control = controlOf(box);
  const inner = {Control.push, Control.moment, Control.file, Control.tick};
  if (control != null && !inner.contains(control)) {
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
  final lined = box.style.lays;
  if (last && box.style.scrolls && !lined && control == null) return null;
  final inside = box.children.where(_flows);
  if (lined) {
    final aligned = inside.where(
      (child) =>
          _aligned(child) == 'baseline' &&
          down(child) < down(inside.first) + tall(inside.first),
    );
    final item = aligned.firstOrNull ?? inside.firstOrNull;
    if (item == null) return null;
    return down(item) +
        (baselineOf(item, shaper, last: false, standing: standing) ??
            tall(item));
  }
  for (final child in last ? inside.toList().reversed : inside) {
    final inner = baselineOf(child, shaper, last: last, standing: standing);
    if (inner != null) return down(child) + inner;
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
