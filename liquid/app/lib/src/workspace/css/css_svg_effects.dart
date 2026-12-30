import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_background.dart';
import 'css_box.dart';
import 'css_clip.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_svg_clip.dart';
import 'css_svg_filter.dart';
import 'css_svg_paint.dart';
import 'css_svg_place.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

typedef SvgSpace = ({Rect bounds, Rect view, Matrix4? place});

final class SvgEffects(
  final AppInk ink,
  final DrawShape draw,
  final DrawShape solid,
) {
  final _open = <Box>{};

  void rest() => _open.clear();

  void _opened(Box box, VoidCallback paint) {
    try {
      paint();
    } finally {
      _open.remove(box);
    }
  }

  static bool on(Box box) =>
      box.style.clip.isNotEmpty ||
      box.style.masked ||
      box.style.filters.isNotEmpty;

  void dress(Canvas canvas, Box box, SvgSpace space, VoidCallback source) =>
      mask(
        canvas,
        box,
        space,
        () => clip(
          canvas,
          box,
          space,
          () => filter(canvas, box, box.style.filters, space, source),
        ),
      );

  void _within(
    Canvas canvas,
    SvgSpace space,
    void Function(VoidCallback Function(VoidCallback source) outside) paint,
  ) {
    final place = space.place;
    if (place == null) return paint((source) => source);
    final back = Matrix4.tryInvert(place);
    if (back == null) return;
    canvas
      ..save()
      ..transform(place.storage);
    paint(
      (source) => () {
        canvas
          ..save()
          ..transform(back.storage);
        source();
        canvas.restore();
      },
    );
    canvas.restore();
  }

  void clip(Canvas canvas, Box box, SvgSpace space, VoidCallback source) {
    final found = drawnClip(box, space.bounds, space.view);
    if (found == null) return source();
    if (!found.worded) {
      final place = space.place;
      final path = place == null
          ? found.path
          : found.path.transform(place.storage);
      return _cut(canvas, path, source);
    }
    final target = shapeNamed(box, clipNamed(box), 'clipPath')!;
    if (!ink.spendMarks(target.all.length)) return source();
    if (!_open.add(target)) return source();
    void shape() => _opened(target, () {
      _within(canvas, space, (_) {
        final plain = (bounds: space.bounds, view: space.view, place: null);
        clip(canvas, target, plain, () {
          if (shapeMatrix(target, space.view) case final matrix?) {
            canvas.transform(matrix.storage);
          }
          canvas.transform(
            shareMatrix(target, 'clipPathUnits', space.bounds).storage,
          );
          for (final child in target.children) {
            solid(canvas, child);
          }
        });
      });
    });
    cutBy(canvas, shape, source);
  }

  void _cut(Canvas canvas, Path path, VoidCallback source) {
    canvas
      ..save()
      ..clipPath(path);
    source();
    canvas.restore();
  }

  void mask(Canvas canvas, Box box, SvgSpace space, VoidCallback source) {
    if (!masking(box)) return source();
    final wide = strokes(box) ? strokeOf(box, space.view.size) / 2 : 0.0;
    void shape() => paintMask(
      canvas,
      space.bounds.inflate(wide),
      box,
      ink,
      (canvas, id, mode) => masked(canvas, box, id, mode, space),
    );
    cutBy(canvas, shape, source);
  }

  static bool masking(Box box) => box.style
      .list('mask-image')
      .any(
        (layer) =>
            layer is Json &&
            (!box.shape ||
                layer['id'] == null ||
                shapeNamed(box, layer['id'], 'mask') != null),
      );

  void masked(
    Canvas canvas,
    Box box,
    Object? id,
    Object? mode,
    SvgSpace space,
  ) {
    final target = shapeNamed(box, id, 'mask');
    if (target == null || !ink.spendMarks(target.all.length)) return;
    if (!_open.add(target)) return;
    final region = unitRect(
      target,
      'maskUnits',
      space.bounds,
      space.view,
      const .fromLTWH(-0.1, -0.1, 1.2, 1.2),
    );
    final alpha = switch (mode) {
      'alpha' => true,
      'luminance' => false,
      _ => target.style.str('mask-type') == 'alpha',
    };
    _opened(target, () {
      _within(canvas, space, (_) {
        canvas.clipRect(region);
        brightened(canvas, alpha: alpha, () {
          final plain = (bounds: space.bounds, view: space.view, place: null);
          dress(canvas, target, plain, () {
            canvas.transform(
              shareMatrix(target, 'maskContentUnits', space.bounds).storage,
            );
            for (final child in target.children) {
              draw(canvas, child);
            }
          });
        });
      });
    });
  }

  void filter(
    Canvas canvas,
    Box box,
    List<Object?> filters,
    SvgSpace space,
    VoidCallback source,
  ) {
    if (filters.isEmpty) return source();
    final last = filters.length - 1;
    void before() =>
        filter(canvas, box, filters.sublist(0, last), space, source);
    switch (filters[last]) {
      case ['url', final id]:
        final graph = shapeNamed(box, id, 'filter');
        if (graph == null || !_open.add(graph)) return before();
        _opened(graph, () {
          _within(canvas, space, (outside) {
            final area = (bounds: space.bounds, view: space.view);
            paintFiltered(canvas, ink, graph, area, outside(before));
          });
        });
      case ['drop-shadow', num x, num y, num blur, final colour]:
        if (!ink.spendLayer()) return before();
        final turned = ink.upright(canvas.getTransform());
        final drawn = ink.kept(canvas, before);
        canvas
          ..save()
          ..translate(x.toDouble(), y.toDouble());
        turned.layer(
          canvas,
          Paint()
            ..imageFilter = blurred(blur, turned)
            ..colorFilter = .mode(
              colourOf(colour) ?? const Color(0x00000000),
              .srcIn,
            ),
          drawn,
        );
        canvas.restore();
        drawn();
      case final part when tints([part]) != null:
        for (final colour in tints([part])!) {
          canvas.saveLayer(null, Paint()..colorFilter = colour);
        }
        before();
        for (final _ in tints([part])!) {
          canvas.restore();
        }
      case final part:
        final turned = ink.upright(canvas.getTransform());
        final made = imageFilter([part], turned);
        if (made == null) return before();
        turned.layer(canvas, Paint()..imageFilter = made, before);
    }
  }
}
