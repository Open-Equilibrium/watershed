import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/tex.dart';

const _sharpness = 4.0;
const _widest = 4000.0;
const _deepest = 50;
const _longest = 1000;
const _settings = TexParserSettings(maxExpand: 300);
final _macro = RegExp(r'\\(new|renew|provide)command');

class const FormulasTooLarge() implements Exception;

class FormulaPictures() {
  var _formulas = 64;
  var _parts = 5000;
  var _pixels = 16000000;

  Future<Map<String, Object>?> draw(String tex, double size) async {
    if (_formulas-- == 0 || tex.length > _longest) {
      throw const FormulasTooLarge();
    }
    if (_macro.hasMatch(tex)) return null;
    final EquationRowNode formula;
    try {
      formula = TexParser(tex, _settings).parse();
    } on Object {
      return null;
    }
    _count(formula, _deepest);
    final boundary = RenderRepaintBoundary();
    final view = RenderView(
      view: WidgetsBinding.instance.platformDispatcher.views.first,
      configuration: const ViewConfiguration(),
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
          child: Math(
            ast: SyntaxTree(greenRoot: formula),
            textStyle: TextStyle(fontSize: size, color: Colors.white),
            onErrorFallback: (_) {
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

  void _count(GreenNode? part, int deeper) {
    if (_parts-- == 0 || deeper == 0) throw const FormulasTooLarge();
    for (final each in part?.children ?? const <GreenNode?>[]) {
      _count(each, deeper - 1);
    }
  }
}
