import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../latex.dart';

const _sharpness = 4.0;
const _widest = 4000.0;

class const FormulasTooLarge() implements Exception;

class FormulaPictures() {
  var _formulas = 64;
  var _parts = 5000;
  var _pixels = 16000000;

  Future<Map<String, Object>?> draw(
    String tex,
    double size, {
    Color color = Colors.white,
  }) async {
    if (_formulas-- == 0) throw const FormulasTooLarge();
    final Latex formula;
    try {
      formula = .read(tex);
    } on LatexProblem catch (problem) {
      if (problem.tooLarge) throw const FormulasTooLarge();
      return null;
    }
    _parts -= formula.parts;
    if (_parts < 0) throw const FormulasTooLarge();
    final boundary = RenderRepaintBoundary();
    final view = RenderView(
      view: WidgetsBinding.instance.platformDispatcher.views.first,
      configuration: const ViewConfiguration(
        logicalConstraints: BoxConstraints(),
      ),
      child: RenderPositionedBox(child: boundary),
    );
    final pipeline = PipelineOwner()..rootNode = view;
    view.prepareInitialFrame();
    try {
      var readable = true;
      final owner = BuildOwner(focusManager: FocusManager());
      final root = RenderObjectToWidgetAdapter<RenderBox>(
        container: boundary,
        child: Directionality(
          textDirection: .ltr,
          child: formula.typeset(
            textStyle: TextStyle(fontSize: size, color: color),
            instead: (_) {
              readable = false;
              return const SizedBox.shrink();
            },
          ),
        ),
      ).attachToRenderTree(owner);
      owner.buildScope(root);
      pipeline.flushLayout();
      if (!readable || boundary.size.isEmpty) return null;
      if (boundary.size.longestSide > _widest) throw const FormulasTooLarge();
      final scaled = boundary.size * _sharpness;
      _pixels -= (scaled.width * scaled.height).ceil();
      if (_pixels < 0) throw const FormulasTooLarge();
      pipeline
        ..flushCompositingBits()
        ..flushPaint();
      final picture = await boundary.toImage(pixelRatio: _sharpness);
      final png = await picture.toByteData(format: .png);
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
}
