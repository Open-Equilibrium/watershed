import 'css_box.dart';
import 'css_inline.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_shape.dart';
import 'css_style.dart';

typedef HostAt = InlineHost Function(double width);

final class TextFlow {
  TextFlow(this.box, this.shaper, this.hostAt, this.basis);

  final Box box;
  final TextShaper shaper;
  final HostAt hostAt;
  final double basis;
  late final _units = unitsOf(box.pieces!, shaper);
  final _placed = <double, InlineLines>{};

  CssStyle get _base => box.parent!.style;

  late final double widest = _wide(double.infinity);

  late final double narrowest = _wide(0, least: true);

  double _wide(double room, {bool least = false}) {
    final host = hostAt(least ? minContent : maxContent);
    return LineBreaker.widest(_breaker(host).lines(room, least: least));
  }

  LineBreaker _breaker(InlineHost host) =>
      LineBreaker(box.pieces!, shaper, (index) {
        final piece = box.pieces![index];
        if (piece.atomic) return host.atomic(piece.host).size.width;
        if (!piece.edge) return 0;
        final (:margin, :border, :padding) = host.sides(piece.host);
        final all = margin + border + padding;
        return piece.kind == PieceKind.open ? all.left : all.right;
      }, _units);

  InlineLines at(double width) {
    if (_placed.length > 4) _placed.clear();
    return _placed[width] ??= _place(width);
  }

  InlineLines _place(double width) {
    final host = hostAt(width);
    final base = _base;
    final clamp = base.map['line-clamp'];
    return LinePlacer(base, box.pieces!, shaper, host, width).place(
      _breaker(host).lines(width),
      align: base.str('text-align', 'start'),
      most: clamp is num ? clamp.round() : null,
      cut: base.clipsX && base.str('text-overflow') == 'ellipsis',
    );
  }
}
