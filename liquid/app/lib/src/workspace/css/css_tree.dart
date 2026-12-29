import 'css_box.dart';
import 'css_columns.dart';
import 'css_control.dart';
import 'css_crossed.dart';
import 'css_inner.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_limits.dart';
import 'css_marker.dart';
import 'css_motion.dart';
import 'css_ruby.dart';
import 'css_spots.dart';
import 'css_style.dart';
import 'css_svg_shape.dart';
import 'css_table.dart';
import 'css_value.dart';

final class KeptBoxes() {
  var _of = Map<Json, Box>.identity();
  final reused = Set<Box>.identity();
  var fresh = false;

  Box? _take(Json node, int number, bool standing) {
    final box = fresh ? null : _of[node];
    if (box == null || box.number != number) return null;
    if (box.source!.standing != standing) return null;
    reused.add(box);
    return box..leave();
  }

  Iterable<Box> get boxes => _of.values;

  void hold(Iterable<Box> boxes) {
    _of = .identity();
    for (final box in boxes) {
      if (box.source case (:final node, standing: _)) _of[node] = box;
    }
  }
}

Box boxesOf(Json tree, List<CssStyle> styles, [KeptBoxes? kept]) {
  final listed = styles.any((style) => style.display == 'list-item');
  final builder = _Builder(styles, listed ? _itemsOf(tree) : null, kept);
  final root = builder._element(tree);
  builder._top.settle(root);
  return root;
}

Map<Json, int> numbersOf(Json tree) {
  final numbers = Map<Json, int>.identity();
  var next = 0;
  void count(Json node) {
    if (node case {'id': null}) {
    } else {
      final at = numbers[node] = next + ((node['id'] as int?) ?? 0);
      if (at < 0 || at >= maxNodes) {
        throw const AppRefused('It has too many elements.');
      }
      next = at + 1;
    }
    for (final child in (node['children'] as List?) ?? const []) {
      if (child is Json) count(child);
    }
  }

  count(tree);
  return numbers;
}

Map<Json, int> _itemsOf(Json tree) {
  final items = Map<Json, int>.identity();
  var last = 0;
  void count(Json node) {
    final known = items.length;
    if (node['n'] case final int by) items[node] = last += by;
    final before = last;
    final list = const {'ol', 'ul', 'menu'}.contains(node['type']);
    if (list) last = 0;
    for (final child in (node['children'] as List?) ?? const []) {
      if (child is Json) count(child);
    }
    if (list) {
      last = before;
    } else if (items.length > known) {
      items[node] ??= before;
    }
  }

  count(tree);
  return items;
}

final class _Builder(
  final List<CssStyle> styles,
  final Map<Json, int>? _items,
  final KeptBoxes? _kept,
) implements BoxMaker {
  late final _tables = TableMaker(this);
  final _top = TopLayer();
  final _through = Map<Json, Box>.identity();
  var _standing = false;

  Box? _via(Json node) => _through.isEmpty ? null : _through[node];

  CssStyle _style(Json node) => styles[node['s']! as int];

  @override
  CssStyle styleOf(Json node) => _style(node);

  @override
  Box whole(Json node) => _element(node);

  @override
  Iterable<Object?> flat(Box owner, List<Object?> children) =>
      _flat(owner, children);

  @override
  Box bare(Json node) =>
      Box(
          node['type']! as String,
          node['props']! as Json,
          _style(node),
          origin: node,
        )
        ..through = _via(node)
        ..sensitive = (node['d'] as int?) ?? 0
        ..leading = _leading(node)
        ..glide = _glide(node)
        ..contains = node['ct'] == true;

  Glide? _glide(Json node, {bool flat = false}) {
    if (node['mv'] case [
      final List<Object?> times,
      final List<Object?> steps,
      final List<Object?> ends,
    ]) {
      return Glide(
        [for (final time in times) number(time)],
        [
          for (final step in steps)
            flat ? styles[step! as int].flat : styles[step! as int],
        ],
        [
          for (final end in ends.cast<List<Object?>>())
            ('${end[0]}', number(end[1])),
        ],
      );
    }
    return null;
  }

  CssStyle? _leading(Json node) =>
      node['f'] is int ? styles[node['f']! as int] : null;

  Box _element(Json node) {
    final number = _items?[node] ?? 1;
    final known = _kept?._take(node, number, _standing);
    if (known != null) return known..through = _via(node);
    final lifted = _top.length;
    final box = _built(node, number);
    if (_kept != null && lifted == _top.length) {
      box.source = (node: node, standing: _standing);
    }
    return box;
  }

  Box _built(Json node, int number) {
    final box = bare(node)..number = number;
    final tag = box.tag;
    if (node['ph'] case final int hint) box.placeholder = styles[hint];
    if (node['mk'] case [final int look, final Object? text]) {
      box
        ..markerStyle = styles[look]
        ..markerText = text == null ? null : '$text';
    }
    final children = (node['children'] as List?) ?? const [];
    if (tag == 'svg') {
      _shapes(box, children);
      return box;
    }
    if (tag == 'img') {
      for (final child in children.whereType<Json>()) {
        _adopt(box, _element(child));
      }
      return box;
    }
    if (box.replaced) {
      if (tag == 'select') box.choosing = node;
      return box;
    }
    if (controlOf(box) == .bar) {
      final drawn = tag == 'progress' && isNative(box.base);
      if (!drawn) fill(box, children.take(1).toList());
      return box;
    }
    if (isTable(box.base)) {
      _tables.make(box, children);
    } else if (box.slides) {
      final fresh = _kept?.fresh;
      _kept?.fresh = true;
      _held(box.base.vertical, () => fill(box, children));
      _kept?.fresh = fresh!;
      _thumb(box);
    } else if (box.base.vertical != _standing) {
      _cross(box, children);
    } else if (_columned(box)) {
      _columns(box, children);
    } else {
      fill(box, children);
    }
    return box;
  }

  void _cross(Box box, List<Object?> children) {
    final inner = Box(standingTag, const {}, standingStyle(box.base));
    _held(box.base.vertical, () => fill(inner, children));
    _adopt(box, inner);
  }

  void _held(bool standing, void Function() fill) {
    final before = _standing;
    _standing = standing;
    fill();
    _standing = before;
  }

  void _thumb(Box range) {
    final thumb = range.inside(thumbTag);
    if (thumb == null) return;
    if (range.base.upended) _upend(range, thumb.parent!);
    final look = [
      range.base,
      thumb.base,
    ].where(isNative).firstOrNull?.str('appearance');
    if (look == null) return;
    final side = 16 * range.base.zoom;
    thumb.style = thumb.base = CssStyle({
      ...thumb.base.map,
      'appearance': look,
      'width': side,
      'height': side,
      'box-sizing': 'border-box',
    });
  }

  void _upend(Box range, Box track) {
    void give(Box box, Json more) =>
        box.style = box.base = CssStyle({...box.base.map, ...more});
    give(track.parent!, const {'flex-direction': 'column'});
    give(track, {'flex-basis': usualRange * range.base.zoom, 'min-height': 0});
  }

  bool _columned(Box box) => isColumned(box.base) && !box.base.lays;

  void _columns(Box box, List<Object?> children) {
    var group = <Object?>[];
    void close() {
      if (group.any((child) => child is Json || '$child'.trim().isNotEmpty)) {
        final look = box.base.inherited;
        final outer = Box(
          columnsTag,
          const {},
          CssStyle({...look, 'display': 'block'}),
        );
        final strip = Box(
          stripTag,
          const {},
          CssStyle({...look, 'display': 'block'}),
        );
        fill(strip, group);
        _adopt(outer, strip);
        _adopt(box, outer);
      }
      group = [];
    }

    for (final child in _flat(box, children)) {
      if (child is Json && spansColumns(_style(child))) {
        close();
        _adopt(box, _element(child));
      } else {
        group.add(child);
      }
    }
    close();
  }

  void _shapes(Box box, List<Object?> children) {
    for (final child in children) {
      if (child is! Json) {
        if ('$child'.trim().isEmpty && !wordedShapes.contains(box.tag)) {
          continue;
        }
        _adopt(box, Box('#text', {'text': '$child'}, box.base)..shape = true);
        continue;
      }
      final made =
          Box(
              child['type']! as String,
              child['props']! as Json,
              _style(child),
              origin: child,
            )
            ..shape = true
            ..sensitive = (child['d'] as int?) ?? 0;
      _adopt(box, made);
      _shapes(made, (child['children'] as List?) ?? const []);
    }
  }

  void _adopt(Box parent, Box child) {
    child.parent = parent;
    parent.children.add(child);
  }

  Iterable<Object?> _flat(
    Box owner,
    List<Object?> children, [
    Box? through,
  ]) sync* {
    for (final child in children) {
      if (through != null && child is Json) _through[child] = through;
      if (through != null &&
          child is! Json &&
          '$child'.trim().isNotEmpty &&
          !_alike(owner, through)) {
        yield _worded('$child', through);
        continue;
      }
      if (child is Json && child['s'] != null) {
        final display = _style(child).display;
        if (display == 'none' || child['off'] == true) continue;
        if (child['bd'] case final int backdrop) {
          _lift(owner, child, styles[backdrop]);
          continue;
        }
        if (display == 'contents') {
          yield* _flat(
            owner,
            (child['children'] as List?) ?? const [],
            _unboxed(owner, child, through),
          );
          continue;
        }
      }
      yield child;
    }
  }

  Box _unboxed(Box owner, Json node, Box? through) {
    final box = Box(
      unboxedTag,
      node['props']! as Json,
      _style(node),
      origin: node,
    )..parent = through ?? owner;
    if (owner.unboxed.isEmpty) owner.unboxed = [];
    owner.unboxed.add(box);
    return box;
  }

  static bool _alike(Box owner, Box through) =>
      same(through.base.inherited, owner.base.inherited) &&
      !through.chain
          .takeWhile((up) => !identical(up, owner))
          .any((up) => up.base.owns || up.base.lends);

  Json _worded(String text, Box through) {
    final node = <String, Object?>{
      'type': wordsTag,
      'props': const <String, Object?>{},
      's': styles.length,
      'children': [text],
    };
    styles.add(CssStyle(through.base.inherited));
    _through[node] = through;
    return node;
  }

  void _lift(Box owner, Json node, CssStyle backdrop) {
    final made = _element(node)..parent = owner;
    final order = made.modalOrder;
    if (order == null) return;
    _top.add(order, made, backdrop.display == 'none' ? null : backdrop);
  }

  Iterable<Object?> _grouped(Box box, List<Object?> children) sync* {
    var parts = <Object?>[];
    var after = <Object?>[];
    for (final child in _flat(box, children)) {
      if (child is Json && isTablePart(_style(child))) {
        parts.addAll(after);
        after = [];
        parts.add(child);
      } else if (parts.isNotEmpty &&
          child is! Json &&
          '$child'.trim().isEmpty) {
        after.add(child);
      } else {
        if (parts.isNotEmpty) yield _tables.anonymous(box, parts);
        yield* after;
        parts = [];
        after = [];
        yield child;
      }
    }
    if (parts.isNotEmpty) yield _tables.anonymous(box, parts);
  }

  @override
  void fill(Box box, List<Object?> children) {
    final items = const {
      'flex',
      'inline-flex',
      'grid',
      'inline-grid',
    }.contains(box.base.display);
    final run = _Run(this, box);
    if (marksInside(box)) run.marker();
    if (children.isEmpty && marksOutside(box)) run.blank();
    final flat = items ? _flat(box, children) : _grouped(box, children);
    for (final child
        in box.base.display == 'ruby' ? run.rubies(box, flat) : flat) {
      if (child is Box) {
        run.end();
        _adopt(box, child);
        continue;
      }
      if (child is! Json) {
        run.text('$child', box);
        continue;
      }
      final style = _style(child);
      if (!items && style.floats && run.float(child, box)) continue;
      final among = !items && !style.loose && !style.floats && style.inlined;
      if (among || child['type'] == wordsTag) {
        run.element(child, style, box);
        continue;
      }
      if (!style.loose) run.end();
      final made = _element(child);
      if (style.loose && !items) {
        run.loose(made, box);
      } else {
        _adopt(box, made);
      }
    }
    run.end();
    if (items && box.children.any((child) => child.base.n('order') != 0)) {
      final order = [...box.children];
      final places = {for (final (index, child) in order.indexed) child: index};
      order.sort((a, b) {
        final by = a.base.n('order').compareTo(b.base.n('order'));
        return by != 0 ? by : places[a]!.compareTo(places[b]!);
      });
      box.children = order;
    }
  }
}

final class _Run(final _Builder builder, final Box box) {
  var pieces = <Piece>[];
  var inlines = <Box>[];
  final open = <Box>[];
  final _leads = <int, String>{};
  var spaced = true;
  Box? _spacer;
  String? last;

  void text(String raw, Box host) {
    final style = host.base;
    final wrap = style.str('white-space', 'normal');
    var text = raw;
    if (wrap == 'pre' || wrap == 'pre-wrap') {
      spaced = false;
    } else {
      text = wrap.startsWith('pre-line')
          ? text
                .replaceAll(RegExp('[ \t]+'), ' ')
                .replaceAll(RegExp(' ?\n ?'), '\n')
          : text.replaceAll(RegExp('[ \t\n\r]+'), ' ');
      if (spaced && text.startsWith(' ') && !_mayPart(host)) {
        text = text.substring(1);
      }
      if (text.isEmpty) return;
      spaced = text.endsWith(' ') || text.endsWith('\n');
      _spacer = spaced ? host : null;
    }
    final given = text;
    final before = last;
    text = style.cased(text, before: before);
    if (given.isNotEmpty) last = .fromCharCode(given.runes.last);
    if (pieces.lastOrNull case final Piece piece
        when piece.kind == .text && identical(piece.host, host)) {
      pieces.last = .joined(piece, text);
    } else {
      pieces.add(Piece(.text, host, text: text));
    }
    if (box.leading == null) return;
    final led = (host.leading ?? style).cased(given, before: before);
    final at = pieces.length - 1;
    _leads[at] = (_leads[at] ?? '') + (led.length == text.length ? led : text);
  }

  bool _mayPart(Box host) =>
      _spacer?.chain
          .takeWhile((up) => !host.within(up))
          .any((up) => up.base.vanishes) ??
      false;

  void marker() {
    final made = Box(markerTag, const {}, markerStyle(box, box.base))
      ..parent = box
      ..atomic = isSymbol(box);
    if (made.atomic) {
      final shell = markerShell(box)?..parent = box;
      if (shell != null) {
        inlines.add(shell);
        pieces.add(Piece(.open, shell));
        made.parent = shell;
      }
      pieces.add(.atomic(made));
      if (shell != null) pieces.add(Piece(.close, shell));
    } else {
      inlines.add(made);
      pieces
        ..add(Piece(.open, made))
        ..add(Piece(.text, made, text: markerText(box)))
        ..add(Piece(.close, made));
    }
    spaced = true;
  }

  void blank() => pieces.add(
    .atomic(
      Box('span', const {}, _blank)
        ..atomic = true
        ..parent = box,
    ),
  );

  void element(Json node, CssStyle style, Box owner) {
    final tag = node['type']! as String;
    if (tag == 'br') {
      pieces.add(Piece(.text, owner, text: '\n'));
      if (box.leading != null) _leads[pieces.length - 1] = '\n';
      spaced = true;
      return;
    }
    final whole =
        !const {'inline', 'ruby'}.contains(style.display) ||
        _whole.contains(tag);
    if (whole) {
      final made = builder._element(node)
        ..atomic = true
        ..parent = owner;
      pieces.add(.atomic(made));
      spaced = false;
      return;
    }
    final made = Box(tag, node['props']! as Json, style.flat, origin: node)
      ..through = builder._via(node)
      ..flat = true
      ..sensitive = (node['d'] as int?) ?? 0
      ..leading = builder._leading(node)?.flat
      ..glide = builder._glide(node, flat: true)
      ..parent = owner;
    inlines.add(made);
    open.add(made);
    pieces.add(Piece(.open, made));
    final children = (node['children'] as List?) ?? const [];
    final flat = builder._flat(made, children);
    for (final child in style.display == 'ruby' ? rubies(made, flat) : flat) {
      if (child is! Json) {
        text('$child', made);
        continue;
      }
      final style = builder._style(child);
      if (style.floats && float(child, made)) continue;
      if (style.loose || !style.inlined) {
        block(builder._element(child), made);
      } else {
        element(child, style, made);
      }
    }
    open.removeLast();
    pieces.add(Piece(.close, made));
  }

  Iterable<Object?> rubies(Box owner, Iterable<Object?> children) {
    final group = <Object?>[];
    for (final child in children) {
      if (child is! Json || !builder._style(child).reads) {
        group.add(child);
        continue;
      }
      final words = [...group];
      final made =
          rubyOf(
              owner.base,
              (base) => builder.fill(base, words),
              builder._element(child),
            )
            ..atomic = true
            ..parent = owner;
      pieces.add(.atomic(made, wordsOf(made)));
      spaced = false;
      group.clear();
    }
    return group;
  }

  bool float(Json node, Box owner) {
    if (pieces.every((piece) => piece.kind == .spot)) return false;
    final made = builder._element(node)
      ..atomic = true
      ..parent = owner;
    pieces.add(.float(made));
    return true;
  }

  void block(Box made, Box owner) {
    if (made.base.loose) return loose(made, owner);
    for (final inline in open.reversed) {
      pieces.add(Piece(.close, inline, edge: inline.clones));
    }
    end();
    builder._adopt(box, made);
    made.parent = owner;
    for (final inline in open) {
      pieces.add(Piece(.open, inline, edge: inline.clones));
    }
  }

  void loose(Box made, Box owner) {
    final around = open.reversed
        .where((up) => up.base.houses(fixed: made.base.position == 'fixed'))
        .firstOrNull;
    if (around == null) {
      builder._adopt(box, made);
    } else {
      if (around.held == null) pieces.add(.spot(holdIn(around)));
      around.held!.children.add(made);
    }
    made.parent = owner;
    pieces.add(.spot(made));
  }

  void _close() {
    final at = pieces.lastIndexWhere((piece) => piece.fills);
    if (at < 0) return;
    final Piece(:text, :host, :atomic) = pieces[at];
    if (atomic || host.tag == markerTag || !text.endsWith(' ')) return;
    final wrap = host.base.str('white-space', 'normal');
    if (wrap == 'pre' || wrap == 'pre-wrap') return;
    pieces[at] = .closing(pieces[at]);
    if (_leads[at] case final lead?) {
      _leads[at] = lead.substring(0, lead.length - 1);
    }
  }

  void end() {
    _close();
    final (list, held, leads) = (pieces, inlines, {..._leads});
    _leads.clear();
    pieces = [];
    inlines = [];
    spaced = true;
    _spacer = null;
    last = null;
    if (!list.any((piece) => piece.fills || piece.edge || piece.leans)) return;
    final made = Box('#text', const {}, box.base, pieces: list)
      ..inlines = held
      ..children = [
        for (final piece in list)
          if (piece.holds || piece.host.tag == heldTag) piece.host,
      ];
    if (box.leading != null &&
        !box.children.any(
          (child) => !child.style.loose && !child.style.floats,
        )) {
      CssStyle look(Piece piece) {
        final host = piece.atomic ? piece.host.parent! : piece.host;
        return host.leading ?? host.style;
      }

      made.leads = [
        for (final (index, piece) in list.indexed)
          .leading(piece, look(piece), leads[index]),
      ];
    }
    builder._adopt(box, made);
  }
}

final _blank = CssStyle(const {'display': 'inline-block'});

const _whole = {
  'img',
  'canvas',
  'svg',
  'input',
  'textarea',
  'select',
  'button',
};
