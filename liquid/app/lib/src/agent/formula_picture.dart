import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_math_fork/flutter_math.dart';

const _sharpness = 4.0;
const _widest = 4000.0;

Future<Map<String, Object>?> formulaPicture(String tex, double size) async {
  var readable = true;
  final boundary = RenderRepaintBoundary();
  final view = RenderView(
    view: WidgetsBinding.instance.platformDispatcher.views.first,
    configuration: const ViewConfiguration(
      logicalConstraints: BoxConstraints(maxWidth: _widest, maxHeight: _widest),
    ),
    child: RenderPositionedBox(child: boundary),
  );
  final pipeline = PipelineOwner()..rootNode = view;
  view.prepareInitialFrame();
  final owner = BuildOwner(focusManager: FocusManager());
  final root = RenderObjectToWidgetAdapter<RenderBox>(
    container: boundary,
    child: Directionality(
      textDirection: TextDirection.ltr,
      child: Math.tex(
        tex,
        textStyle: TextStyle(fontSize: size, color: Colors.white),
        onErrorFallback: (_) {
          readable = false;
          return const SizedBox.shrink();
        },
      ),
    ),
  ).attachToRenderTree(owner);
  owner.buildScope(root);
  pipeline
    ..flushLayout()
    ..flushCompositingBits()
    ..flushPaint();
  try {
    if (!readable || boundary.size.isEmpty) return null;
    final picture = await boundary.toImage(pixelRatio: _sharpness);
    final png = await picture.toByteData(format: ui.ImageByteFormat.png);
    picture.dispose();
    return {
      'image': base64Encode(Uint8List.sublistView(png!)),
      'width': boundary.size.width,
      'height': boundary.size.height,
    };
  } finally {
    pipeline.rootNode = null;
    view.dispose();
  }
}
