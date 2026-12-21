import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:flutter/widgets.dart' show SizedBox, WidgetSpan;

import 'css_box.dart';
import 'css_ink.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_replaced.dart';
import 'css_style.dart';
import 'css_value.dart';

final class BoxMeasure implements LayoutHost {
  BoxMeasure(this.ink);

  final AppInk ink;
  Size Function(Box box, double width)? widget;

  @override
  Size? natural(Box box) => naturalSize(box, ink.images);

  InlineSpan _span(Box box, {bool black = false}) => TextSpan(
    children: [
      for (final piece in box.pieces!)
        if (piece.atomic)
          WidgetSpan(
            alignment: PlaceholderAlignment.baseline,
            baseline: TextBaseline.alphabetic,
            child: const SizedBox.shrink(),
          )
        else
          TextSpan(
            text: piece.text,
            style: (piece.box?.style ?? piece.style).text(
              ink.fonts,
              ink: black ? const Color(0xff000000) : null,
            ),
          ),
    ],
  );

  TextPainter painterOf(Box box, {bool black = false}) {
    if (!black) {
      if (box.painter case final painter?) return painter;
    }
    final style = box.style;
    final container = box.parent!.base;
    final clamp = container.map['line-clamp'];
    final ellipsis =
        container.str('text-overflow') == 'ellipsis' && style.nowrap;
    final align = switch (style.str('text-align', 'start')) {
      'right' || 'end' => TextAlign.right,
      'center' => TextAlign.center,
      'justify' => TextAlign.justify,
      _ => TextAlign.left,
    };
    final painter = TextPainter(
      text: _span(box, black: black),
      textDirection: TextDirection.ltr,
      textAlign: align,
      maxLines: clamp is num
          ? clamp.round()
          : ellipsis
          ? 1
          : null,
      ellipsis: clamp is num || ellipsis ? '…' : null,
      strutStyle: StrutStyle.fromTextStyle(
        style.text(ink.fonts),
        forceStrutHeight: false,
      ),
    );
    if (black) return painter;
    return box.painter = painter;
  }

  void _place(Box box, TextPainter painter, double width) {
    if (box.children.isEmpty) return;
    painter.setPlaceholderDimensions(
      box.holes = [
        for (final piece in box.pieces!)
          if (piece.atomic) _atomic(piece.box!, width, box.base),
      ],
    );
  }

  PlaceholderDimensions _atomic(Box box, double width, CssStyle around) {
    final layout = box.layout ??= BoxLayout(box, this);
    final shared = width >= 0 && box.style.map['width'] is List;
    var size = layout.compute(shared ? width : maxContent, maxContent);
    if (width >= 0 && size.width > width) {
      size = layout.compute(width, maxContent);
    }
    final margin = _margin(box, width);
    final full = margin.inflateSize(size);
    final rise = switch (box.style.str('vertical-align', 'baseline')) {
      'top' || 'text-top' => _ascent(around).$1,
      'middle' => full.height / 2 + around.fontSize * 0.25,
      'bottom' ||
      'text-bottom' => full.height - _ascent(around).$2 + _ascent(around).$1,
      final place =>
        margin.top +
            (_baseline(box) ?? size.height + margin.bottom) +
            switch (place) {
              'super' => around.fontSize * 0.33,
              'sub' => around.fontSize * -0.2,
              _ => 0,
            },
    };
    return PlaceholderDimensions(
      size: full,
      alignment: PlaceholderAlignment.baseline,
      baseline: TextBaseline.alphabetic,
      baselineOffset: rise,
    );
  }

  final _ascents = Expando<(double, double)>();

  (double, double) _ascent(CssStyle style) => _ascents[style] ??= () {
    final painter = TextPainter(
      text: TextSpan(text: 'x', style: style.text(ink.fonts)),
      textDirection: TextDirection.ltr,
    )..layout();
    final base = painter.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    final made = (base, painter.height);
    painter.dispose();
    return made;
  }();

  EdgeInsets _margin(Box box, double width) {
    double side(String name) =>
        resolve(box.style.map['margin-$name'], math.max(0, width));
    return EdgeInsets.fromLTRB(
      side('left'),
      side('top'),
      side('right'),
      side('bottom'),
    );
  }

  double? _baseline(Box box) {
    if (box.isText) {
      return box.painter?.computeDistanceToActualBaseline(
        TextBaseline.alphabetic,
      );
    }
    if (box.tag == 'input' || box.tag == 'select') {
      return box.size.height / 2 + box.style.fontSize * 0.35;
    }
    if (box.clips && !box.tag.startsWith('button')) return null;
    for (final child in box.children) {
      if (child.style.position == 'absolute' || child.shape) continue;
      final inner = _baseline(child);
      if (inner != null) return child.pos.dy + inner;
    }
    return null;
  }

  @override
  (double, double, double) measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
  ) {
    if (!box.isText) return _replaced(box, knownWidth, knownHeight, width);
    final painter = painterOf(box);
    if (box.children.isNotEmpty || painter.plainText.isEmpty) {
      _place(box, painter, width);
    }
    final most = math.max(0.0, width >= 0 ? width : double.infinity);
    double made;
    if (knownWidth >= 0) {
      made = knownWidth;
    } else {
      painter.layout();
      made = width == minContent
          ? (box.style.nowrap
                ? painter.maxIntrinsicWidth
                : painter.minIntrinsicWidth)
          : math.min(painter.maxIntrinsicWidth, most);
      made += 0.02;
    }
    painter.layout(
      maxWidth: box.style.nowrap && painter.ellipsis == null
          ? double.infinity
          : made,
    );
    return (
      made,
      knownHeight >= 0 ? knownHeight : painter.height,
      painter.computeDistanceToActualBaseline(TextBaseline.alphabetic),
    );
  }

  @override
  void settle(Box box) {
    final painter = painterOf(box);
    _place(box, painter, box.size.width);
    final wide = box.style.nowrap && painter.ellipsis == null;
    painter.layout(
      minWidth: box.size.width,
      maxWidth: wide ? double.infinity : box.size.width,
    );
    if (wide && painter.width > box.size.width + 0.5) {
      painter.layout(maxWidth: double.infinity);
    }
    box.content = painter.size;
    if (box.children.isEmpty) return;
    final places = painter.inlinePlaceholderBoxes ?? const [];
    for (final (index, child) in box.children.indexed) {
      if (index >= places.length) break;
      final margin = _margin(child, box.size.width);
      child
        ..anchor = box
        ..pos = places[index].toRect().topLeft + margin.topLeft;
    }
  }

  (double, double, double) _replaced(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
  ) {
    if (!box.isWidget) {
      final own = natural(box) ?? Size.zero;
      final (made, tall) = replacedSize(
        box,
        own,
        knownWidth,
        knownHeight,
        width,
      );
      return (made, tall, -1);
    }
    final room = widgetRoom(box, knownWidth, width);
    final size = widget?.call(box, room) ?? Size(room, 24);
    return (
      knownWidth >= 0 ? knownWidth : size.width,
      knownHeight >= 0 ? knownHeight : size.height,
      -1,
    );
  }
}
