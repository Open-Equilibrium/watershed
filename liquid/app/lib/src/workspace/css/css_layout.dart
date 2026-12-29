import 'dart:typed_data';

import 'package:flutter/painting.dart';

import 'css_beside.dart';
import 'css_box.dart';
import 'css_columns.dart';
import 'css_control.dart';
import 'css_crossed.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_layout_native.dart';
import 'css_replaced.dart';
import 'css_spots.dart';
import 'css_value.dart';

final class BoxLayout(
  Box top,
  final LayoutHost host, {
  final bool standing = false,
}) {
  this {
    _visit(top);
    _encoded = [for (final box in boxes) _style(box)];
    _tree = LayoutTree([
      for (final (index, box) in boxes.indexed)
        {
          's': _encoded[index],
          'c': [for (final child in _inside(box)) child.node],
          'm': _measured(box),
          if (box.pieces case final pieces?)
            'f': pieces.where((piece) => piece.kind == .float).length,
        },
    ]);
  }

  final boxes = <Box>[];
  Box get root => boxes.first;
  late List<Json> _encoded;
  late final LayoutTree _tree;
  Float32List? _out;
  (double, double)? _space;
  var _stale = true;

  static bool _measured(Box box) =>
      box.isText || box.replaced || box.tag == columnsTag || box.crosses;

  static Iterable<Box> _inside(Box box) =>
      _measured(box) ? const [] : box.children.where((child) => !child.isRoom);

  void _visit(Box box) {
    box
      ..node = boxes.length
      ..layout = this;
    boxes.add(box);
    _inside(box).forEach(_visit);
  }

  Json _style(Box box) {
    final style = standing ? lying(_physical(box)) : _physical(box);
    return switch (box.room) {
      null => style,
      final room => roomed(style, room),
    };
  }

  Json _physical(Box box) => switch (box.pulled) {
    null => _styled(box),
    final size => {
      ..._styled(box),
      'width': size.width,
      'height': size.height,
      'box-sizing': 'border-box',
    },
  };

  Json _styled(Box box) {
    if (box.isText) {
      final gone =
          box.parent!.base.lays &&
          box.pieces!.every((piece) => piece.host.hidden);
      return gone ? const {'display': 'none'} : const {};
    }
    if (box.hidden && !box.style.hidden) return const {'display': 'none'};
    if (controlOf(box) case final control?) {
      final style = controlStyle(box, control);
      return box.crosses ? aroundCrossed(box, style) : style;
    }
    if (box.crosses) return aroundCrossed(box, box.style.layout);
    if (box.tag == standingTag) {
      final style = box.style.layout;
      final button = controlOf(box.parent!) == .push;
      return button && box.style.display == 'block'
          ? {...style, 'centers': 'safe'}
          : style;
    }
    return box.replaced || box.isField
        ? replacedStyle(box, host.natural(box))
        : {
            ...box.style.layout,
            ...?box.tabled,
            if (box.style.display == 'block' &&
                (box.tag == 'fieldset' || isColumned(box.style)))
              'display': 'flow-root',
            if (box.legend case final legend?)
              'legend': box.children.indexOf(legend),
          };
  }

  void restyle(Box box) {
    final style = _style(box);
    if (same(style, _encoded[box.node])) return;
    _encoded[box.node] = style;
    _tree.style(box.node, style);
    _stale = true;
  }

  void dirty(Box box) {
    _tree.dirty(box.node);
    _stale = true;
  }

  Size compute(
    double width,
    double height, {
    bool fit = false,
    bool fresh = false,
  }) {
    if (fresh || _stale || _space != (width, height)) {
      _space = (width, height);
      _stale = false;
      for (final box in boxes) {
        box.flow?.around = null;
      }
      _out = _tree.compute(
        width,
        height,
        (
          node,
          knownWidth,
          knownHeight,
          width,
          height,
          basis,
          around, {
          required widthOnly,
        }) => host.measure(
          boxes[node],
          knownWidth,
          knownHeight,
          width,
          height,
          basis,
          around,
          widthOnly: widthOnly,
        ),
        fit: fit,
      );
      _apply();
    }
    return Size(_out![3], _out![4]);
  }

  void _apply() {
    final out = _out!;
    for (final (index, box) in boxes.indexed) {
      final at = index * layoutFields;
      double f(int field) => out[at + field];
      if (index > 0) {
        final around = f(0).toInt();
        final room = out[around * layoutFields + 4];
        box
          ..anchor = boxes[around]
          ..pos =
              (standing
                  ? Offset(room - f(2) - f(4), f(1))
                  : Offset(f(1), f(2))) +
              ledBy(
                box.style.loose ? null : box.parent,
                box.anchor!.contentRect.size,
              );
      }
      Size sized(int field) => standing
          ? Size(f(field + 1), f(field))
          : Size(f(field), f(field + 1));
      EdgeInsets edged(EdgeInsets edges) => standing ? stood(edges) : edges;
      EdgeInsets edges(int field) =>
          edged(.fromLTRB(f(field), f(field + 1), f(field + 2), f(field + 3)));
      box
        ..size = sized(3)
        ..content = sized(5)
        ..border = edges(7)
        ..inset = edged(.only(top: f(15), bottom: f(16)))
        ..padding = edges(11);
      if (box.scroll != .zero &&
          !box.crosses &&
          !box.chain.any((up) => up.hidden)) {
        box.scroll = box.bounded(box.scroll);
      }
      for (final inline in box.inlines) {
        inline.anchor = null;
      }
    }
    for (final box in boxes) {
      if (box.isText || box.tag == columnsTag || box.crosses) host.settle(box);
    }
    for (final box in boxes) {
      box.grid?.place();
      if (box.slides) slide(box);
    }
  }
}

abstract interface class LayoutHost() {
  double get view;

  Measured measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
    double basis,
    List<Band>? around, {
    bool widthOnly = false,
  });

  Natural? natural(Box box);

  void settle(Box box);

  void stage(Box box);
}
