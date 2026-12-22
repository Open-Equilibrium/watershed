import 'dart:typed_data';

import 'package:flutter/painting.dart';

import 'css_beside.dart';
import 'css_box.dart';
import 'css_columns.dart';
import 'css_control.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_layout_native.dart';
import 'css_replaced.dart';
import 'css_spots.dart';
import 'css_value.dart';

final class BoxLayout {
  BoxLayout(this.root, this.host) {
    _visit(root);
    _encoded = [for (final box in boxes) _style(box)];
    _tree = LayoutTree([
      for (final (index, box) in boxes.indexed)
        {
          's': _encoded[index],
          'c': [for (final child in _inside(box)) child.node],
          'm': _measured(box),
          if (box.pieces case final pieces?)
            'f': pieces.where((piece) => piece.kind == PieceKind.float).length,
        },
    ]);
  }

  final Box root;
  final LayoutHost host;
  final boxes = <Box>[];
  late List<Json> _encoded;
  late final LayoutTree _tree;
  Float32List? _out;
  (double, double)? _space;
  var _stale = true;

  static bool _measured(Box box) =>
      box.isText || box.kit != null || box.replaced || box.tag == columnsTag;

  static Iterable<Box> _inside(Box box) =>
      _measured(box) ? const [] : box.children.where((child) => !child.isRoom);

  void _visit(Box box) {
    box
      ..node = boxes.length
      ..layout = this;
    boxes.add(box);
    _inside(box).forEach(_visit);
  }

  Json _style(Box box) => switch (box.pulled) {
    null => _styled(box),
    final size => {
      ..._styled(box),
      'width': size.width,
      'height': size.height,
      'box-sizing': 'border-box',
    },
  };

  Json _styled(Box box) {
    if (box.isText) return const {};
    if (controlOf(box) case final control?) return controlStyle(box, control);
    return box.replaced || box.isWidget
        ? replacedStyle(box, host.natural(box))
        : {
            ...box.style.layout,
            ...?box.tabled,
            if (box.tag == 'fieldset' && box.style.display == 'block')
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
        (node, knownWidth, knownHeight, width, height, basis, around) =>
            host.measure(
              boxes[node],
              knownWidth,
              knownHeight,
              width,
              height,
              basis,
              around,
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
        box
          ..anchor = boxes[f(0).toInt()]
          ..pos =
              Offset(f(1), f(2)) +
              ledBy(
                box.style.loose ? null : box.parent,
                box.anchor!.contentRect.size,
              );
      }
      box
        ..size = Size(f(3), f(4))
        ..content = Size(f(5), f(6))
        ..border = EdgeInsets.fromLTRB(f(7), f(8), f(9), f(10))
        ..inset = EdgeInsets.only(top: f(15), bottom: f(16))
        ..padding = EdgeInsets.fromLTRB(f(11), f(12), f(13), f(14));
      final range = box.scrollRange;
      box.scroll = Offset(
        box.scroll.dx.clamp(0, range.width),
        box.scroll.dy.clamp(0, range.height),
      );
      if (box.isText || box.tag == columnsTag) host.settle(box);
    }
    for (final box in boxes) {
      box.grid?.place();
      if (box.slides) slide(box);
    }
  }
}

abstract interface class LayoutHost {
  Measured measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
    double basis,
    List<Band>? around,
  );

  Natural? natural(Box box);

  void settle(Box box);

  void stage(Box box);
}
