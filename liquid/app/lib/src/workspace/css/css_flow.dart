import 'css_box.dart';
import 'css_inline.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

const _balanced = 6;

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
    final indent = resolve(_base.map['text-indent'], 0);
    return LineBreaker.widest(
      _breaker(host).lines(room, least: least, indent: indent),
    );
  }

  List<Line> _broken(InlineHost host, double width, double indent) {
    List<Line> at(double room) => _breaker(host).lines(room, indent: indent);
    final usual = at(width);
    final count = usual.length;
    if (_base.str('text-wrap-style') != 'balance' ||
        _base.nowrap ||
        count < 2 ||
        count > _balanced) {
      return usual;
    }
    var (least, most, best) = (0.0, width, usual);
    while (most - least > 1 / 64) {
      final middle = (least + most) / 2;
      final tried = at(middle);
      if (tried.length > count || LineBreaker.widest(tried) > middle + 0.01) {
        least = middle;
      } else {
        (most, best) = (middle, tried);
      }
    }
    return best;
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
    final indent = resolve(base.map['text-indent'], width);
    return LinePlacer(base, box.pieces!, shaper, host, width).place(
      _broken(host, width, indent),
      align: base.str('text-align', 'start'),
      last: base.str('text-align-last', 'auto'),
      indent: indent,
      most: clamp is num ? clamp.round() : null,
      cut: base.clipsX && base.str('text-overflow') == 'ellipsis',
    );
  }
}
