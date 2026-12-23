import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/light_seam.dart';

Finder get seams => find.byWidgetPredicate(
  (widget) => widget is LightSeam && widget.change != null,
);

Finder seamOver(Finder place) => find.ancestor(of: place, matching: seams);

int lit(WidgetTester tester) => tester
    .widgetList<CustomPaint>(
      find.descendant(
        of: find.byType(LightSeam),
        matching: find.byType(CustomPaint),
      ),
    )
    .where(
      (paint) => paint.foregroundPainter.runtimeType.toString() == '_Light',
    )
    .length;
