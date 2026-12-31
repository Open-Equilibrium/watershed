import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

typedef Json = Map<String, Object?>;

abstract interface class AppEngine {
  Future<AppSurface> open(String script, void Function(Json said) said);
}

abstract interface class AppSurface {
  Future<void> tell(String message);
  void size(Size size);
  void place(Rect inWindow);
  void window(double top, double height);
  Future<void> presented();
  Widget view();
  Future<ui.Image?> picture();
  Future<void> focus({required bool on});
  bool key(KeyEvent event);
  Future<void> close();
}
