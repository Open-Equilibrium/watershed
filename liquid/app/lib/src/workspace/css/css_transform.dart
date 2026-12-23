import 'dart:math' as math;
import 'dart:ui';

import 'package:vector_math/vector_math_64.dart';

import 'css_turns.dart';
import 'css_value.dart';

Matrix4 matrixOf(List<Object?> functions, Size size) {
  final matrix = Matrix4.identity();
  for (final raw in functions) {
    final part = raw! as List<Object?>;
    double at(int index) => number(part[index]);
    double turn(int index) => at(index) * math.pi / 180;
    switch (part.first) {
      case 'translate':
        matrix.translateByDouble(
          resolve(part[1], size.width),
          resolve(part[2], size.height),
          resolve(part[3], 0),
          1,
        );
      case 'scale':
        matrix.scaleByDouble(at(1), at(2), at(3), 1);
      case 'rotate':
        final axis = Vector3(at(1), at(2), at(3));
        if (axis.length2 > 0) {
          matrix.multiply(_spun(axis.normalized(), turn(4)));
        }
      case 'skew':
        matrix.multiply(
          Matrix4.identity()
            ..setEntry(0, 1, math.tan(turn(1)))
            ..setEntry(1, 0, math.tan(turn(2))),
        );
      case 'perspective' when part[1] != null:
        matrix.multiply(Matrix4.identity()..setEntry(3, 2, -1 / at(1)));
      case 'between':
        final (from, to) = (
          matrixOf(part[1]! as List<Object?>, size),
          matrixOf(part[2]! as List<Object?>, size),
        );
        matrix.multiply(between(from, to, at(3)));
      case 'matrix':
        matrix.multiply(Matrix4.fromList([for (var i = 1; i < 17; i++) at(i)]));
    }
  }
  return matrix;
}

const _widest = 3.4e38;

Matrix4 finite(Matrix4 matrix) =>
    matrix.storage.every((value) => value.abs() < _widest)
    ? matrix
    : .diagonal3Values(0, 0, 1);

bool inverts(Matrix4 matrix) => matrix.determinant().abs() >= 1e-9;

Matrix4 _spun(Vector3 axis, double turn) =>
    evened(.identity()..rotate(axis, turn));

Matrix4 evened(Matrix4 matrix) {
  final values = matrix.storage;
  for (var index = 0; index < 12; index++) {
    final whole = values[index].roundToDouble();
    if ((values[index] - whole).abs() < 1e-12) values[index] = whole;
  }
  return matrix;
}

Matrix4 attributeMatrix(String text) {
  final matrix = Matrix4.identity();
  for (final found in RegExp(r'(\w+)\s*\(([^)]*)\)').allMatches(text)) {
    final args = numbers(found[2]!.replaceAll(RegExp('px|deg'), ''));
    double at(int index, [double fallback = 0]) =>
        index < args.length ? number(args[index]) : fallback;
    switch (found[1]) {
      case 'translate':
        matrix.translateByDouble(at(0), at(1), 0, 1);
      case 'scale':
        matrix.scaleByDouble(at(0, 1), at(1, at(0, 1)), 1, 1);
      case 'rotate':
        matrix
          ..translateByDouble(at(1), at(2), 0, 1)
          ..multiply(_spun(Vector3(0, 0, 1), at(0) * math.pi / 180))
          ..translateByDouble(-at(1), -at(2), 0, 1);
      case 'skewX':
        matrix.multiply(
          Matrix4.identity()..setEntry(0, 1, math.tan(at(0) * math.pi / 180)),
        );
      case 'skewY':
        matrix.multiply(
          Matrix4.identity()..setEntry(1, 0, math.tan(at(0) * math.pi / 180)),
        );
      case 'matrix':
        matrix.multiply(
          Matrix4.fromList([
            at(0),
            at(1),
            0,
            0,
            at(2),
            at(3),
            0,
            0,
            0,
            0,
            1,
            0,
            at(4),
            at(5),
            0,
            1,
          ]),
        );
    }
  }
  return finite(matrix);
}
