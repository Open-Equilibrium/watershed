import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_value.dart';

const standingTag = '#standing';

const _turns = {
  'top': 'left',
  'right': 'top',
  'bottom': 'right',
  'left': 'bottom',
  'width': 'height',
  'height': 'width',
};

final _named = RegExp(
  r'^(margin-|padding-|border-|min-|max-|contain-intrinsic-|)'
  r'(top|right|bottom|left|width|height)(-width)?$',
);

Json lying(Json layout) => {
  for (final MapEntry(:key, :value) in layout.entries)
    if (_named.firstMatch(key) case final named?)
      '${named[1]}${_turns[named[2]]}${named[3] ?? ''}': value
    else if (key == 'overflow-x')
      'overflow-y': value
    else if (key == 'overflow-y')
      'overflow-x': value
    else if (key == 'natural')
      key: _naturally(value! as List)
    else if (key == 'aspect-ratio')
      key: _shaped(value)
    else
      key: value,
};

List<Object?> _naturally(List<Object?> given) {
  final [width, height, ratio, ...more] = given;
  return [height, width, ratio is num ? 1 / ratio : null, ...more];
}

Object? _shaped(Object? ratio) => switch (ratio) {
  final num ratio when ratio > 0 => 1 / ratio,
  [final Object? auto, final num ratio] when ratio > 0 => [auto, 1 / ratio],
  _ => ratio,
};

EdgeInsets laid(EdgeInsets edges) =>
    .fromLTRB(edges.top, edges.right, edges.bottom, edges.left);

EdgeInsets stood(EdgeInsets edges) =>
    .fromLTRB(edges.bottom, edges.left, edges.top, edges.right);

Rect stoodIn(double width, Rect rect) =>
    .fromLTWH(width - rect.bottom, rect.left, rect.height, rect.width);

const _inner = {
  'row-gap',
  'column-gap',
  'justify-content',
  'justify-items',
  'align-content',
  'align-items',
  'flex-direction',
  'flex-wrap',
  'grid-template-rows',
  'grid-template-columns',
  'grid-template-areas',
  'grid-auto-rows',
  'grid-auto-columns',
  'grid-auto-flow',
};

CssStyle standingStyle(CssStyle own) => CssStyle({
  ...own.inherited,
  'display': switch (own.display) {
    'flex' || 'inline-flex' => 'flex',
    'grid' || 'inline-grid' => 'grid',
    _ => 'block',
  },
  for (final MapEntry(:key, :value) in own.map.entries)
    if (_inner.contains(key)) key: value,
});

extension Crossing on Box {
  bool get crosses => children.firstOrNull?.tag == standingTag;
}

Json aroundCrossed(Box box, Json layout) => {
  for (final MapEntry(:key, :value) in layout.entries)
    if (!_inner.contains(key) && key != 'centers') key: value,
  'display': box.style.display == 'none' ? 'none' : 'flow-root',
  'crosses': _flowsIn(box) ? 'block' : 'item',
};

bool _flowsIn(Box box) =>
    !box.base.loose &&
    !(box.parent?.base.display ?? 'block').contains(RegExp('flex|grid'));

Json roomed(Json style, CrossedRoom room) => {
  ...style,
  'box-sizing': 'border-box',
  'width': ?room.along,
  'height': ?room.across,
  'padding-left': room.padding.left,
  'padding-top': room.padding.top,
  'padding-right': room.padding.right,
  'padding-bottom': room.padding.bottom,
};

Measured measureCrossed(
  Box box,
  LayoutHost host, {
  required double knownWidth,
  required double knownHeight,
  required double height,
}) {
  final known = knownHeight >= 0;
  final along = known
      ? knownHeight
      : height >= 0 || height == minContent
      ? height
      : host.view;
  final size = _compute(box, host, (
    along: known ? along : null,
    across: knownWidth >= 0 ? knownWidth : null,
    padding: .zero,
  ), along);
  return (
    width: size.height,
    height: size.width,
    baseline: -1,
    reach: 0,
    deep: 0,
    floats: const [],
  );
}

Size _compute(Box box, LayoutHost host, CrossedRoom room, double along) {
  _limit(box);
  final inner = box.children.single;
  final layout = inner.layout ??= BoxLayout(
    inner,
    host,
    standing: inner.base.vertical,
  );
  if (inner.room != room) {
    inner.room = room;
    layout.restyle(inner);
  }
  return layout.compute(
    along,
    room.across ?? maxContent,
    fit: room.along == null,
  );
}

void _limit(Box box) {
  var depth = 0;
  for (Box? up = box; up != null; up = up.parent) {
    if (up.crosses && ++depth > maxCrossings) {
      throw const AppRefused('Its writing modes nest too deeply.');
    }
  }
}

void settleCrossed(Box box, LayoutHost host) {
  final inner = box.children.single;
  final Size(:width, :height) = box.inner.size;
  final standing = inner.base.vertical;
  _compute(box, host, (
    along: standing ? height : width,
    across: standing ? width : height,
    padding: standing ? laid(box.padding) : stood(box.padding),
  ), standing ? height : width);
  inner
    ..anchor = box
    ..pos = box.border.topLeft;
  box
    ..content = Size(
      math.max(width, inner.content.width),
      math.max(height, inner.content.height),
    )
    ..scroll = box.bounded(box.scroll);
}
