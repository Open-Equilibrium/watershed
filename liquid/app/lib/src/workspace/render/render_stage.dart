import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../../theme/theme.dart';
import '../app_view.dart';
import '../css/css_box.dart';
import '../css/css_view.dart';
import '../css/css_words.dart';

const _edge = 16.0;
const _tallest = 16000.0;
const _heaviest = 5 << 20;

final class AwakeBinding extends WidgetsFlutterBinding {
  @override
  void handleAppLifecycleStateChanged(AppLifecycleState state) =>
      super.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
}

class RenderStage extends StatelessWidget {
  RenderStage({
    required this.app,
    this.dark = false,
    this.reduced = false,
    this.width = 760,
  }) : super(key: GlobalKey());

  final AppView app;
  final bool dark;
  final bool reduced;
  final double width;
  final scroll = ScrollController();
  final _picture = GlobalKey();

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: liquidTheme(dark ? Brightness.dark : Brightness.light),
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
      child: child!,
    ),
    home: Scaffold(
      body: LayoutBuilder(
        builder: (context, size) => SingleChildScrollView(
          controller: scroll,
          child: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: _picture,
              child: Builder(
                builder: (context) => Container(
                  color: Theme.of(context).scaffoldBackgroundColor,
                  width: width + 2 * _edge,
                  padding: const EdgeInsets.all(_edge),
                  child: ListenableBuilder(
                    listenable: app,
                    builder: (_, _) => app.tree == null
                        ? const SizedBox(height: 40)
                        : CssView(app: app, height: size.maxHeight - 2 * _edge),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Future<(Uint8List, ui.Image)> picture() async {
    final boundary =
        _picture.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    var ratio = math.min(2.0, _tallest / boundary.size.height);
    while (true) {
      final image = await boundary.toImage(pixelRatio: ratio);
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      final bytes = data!.buffer.asUint8List();
      if (bytes.length <= _heaviest || ratio < 0.25) return (bytes, image);
      image.dispose();
      ratio /= 2;
    }
  }
}

Future<CssViewState> shownView(AppView app) async {
  for (var tries = 0; tries < 400; tries++) {
    await Future<void>.delayed(const Duration(milliseconds: 25));
    if (app.error case final error?) throw 'The App failed: $error';
    final view = viewIn(WidgetsBinding.instance.rootElement!);
    if (view != null && view.scene.root != null) return view;
  }
  throw 'The App drew nothing.';
}

CssViewState? viewIn(Element element) {
  if (element case StatefulElement(state: final CssViewState view)) return view;
  CssViewState? found;
  element.visitChildren((child) => found ??= viewIn(child));
  return found;
}

Iterable<String> widerThanApp(CssViewState view) {
  final root = view.scene.root!;
  return [
    for (final box in root.all)
      if (!box.isText &&
          !box.shape &&
          box.style.position != 'absolute' &&
          !_scrolledOrUnseen(box) &&
          box.global.dx + box.size.width > root.size.width + 1)
        '<${box.tag}> “${wordsOf(box)}”',
  ];
}

bool _scrolledOrUnseen(Box box) {
  for (var at = box.parent; at != null; at = at.parent) {
    final unseen = at.clips && at.size.shortestSide <= 1;
    if (unseen || {'auto', 'scroll'}.contains(at.style.str('overflow-x', ''))) {
      return true;
    }
  }
  return false;
}
