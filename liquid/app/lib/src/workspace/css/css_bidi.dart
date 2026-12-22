import 'dart:typed_data';

import 'css_box.dart';
import 'css_style.dart';

enum _Kind { l, r, al, en, es, et, an, cs, nsm, bn, b, s, ws, on }

final _turning = RegExp(
  '[\u0590-\u08ff\u200f\ufb1d-\ufdff\ufe70-\ufeff'
  '\u{10800}-\u{10fff}\u{1e800}-\u{1efff}]',
  unicode: true,
);
final _letter = RegExp(r'[\p{L}\p{N}]', unicode: true);
final _mark = RegExp(r'\p{M}', unicode: true);

const _brackets = {
  0x28: 0x29,
  0x5b: 0x5d,
  0x7b: 0x7d,
  0x27e8: 0x27e9,
  0x3008: 0x3009,
  0x300a: 0x300b,
  0x300c: 0x300d,
  0x300e: 0x300f,
  0x3010: 0x3011,
  0xff08: 0xff09,
  0xff3b: 0xff3d,
};

_Kind _arabic(int code) => switch (code) {
  <= 0x605 || >= 0x660 && <= 0x669 || 0x66b || 0x66c || 0x6dd => _Kind.an,
  0x606 || 0x607 || 0x60e || 0x60f || 0x6de || 0x6e9 => _Kind.on,
  0x609 || 0x60a || 0x66a => _Kind.et,
  0x60c => _Kind.cs,
  >= 0x6f0 && <= 0x6f9 => _Kind.en,
  _ => _Kind.al,
};

_Kind _kindOf(int code) {
  switch (code) {
    case >= 0x61 && <= 0x7a || >= 0x41 && <= 0x5a || 0x200e:
      return _Kind.l;
    case >= 0x30 && <= 0x39 || 0xb2 || 0xb3 || 0xb9:
      return _Kind.en;
    case 0x2070 || >= 0x2074 && <= 0x2079 || >= 0x2080 && <= 0x2089:
      return _Kind.en;
    case 0x0a:
      return _Kind.b;
    case 0x09:
      return _Kind.s;
    case 0x20 || >= 0x2000 && <= 0x200a || 0x2028 || 0x205f || 0x3000:
      return _Kind.ws;
    case 0x2b || 0x2d || 0x207a || 0x207b || 0x208a || 0x208b || 0x2212:
      return _Kind.es;
    case 0x2c || 0x2e || 0x2f || 0x3a || 0xa0 || 0x202f || 0x2044:
      return _Kind.cs;
    case >= 0x23 && <= 0x25 || >= 0xa2 && <= 0xa5 || 0xb0 || 0xb1:
      return _Kind.et;
    case >= 0x2030 && <= 0x2034 || >= 0x20a0 && <= 0x20cf || 0x2213:
      return _Kind.et;
    case 0xad || >= 0x200b && <= 0x200d || >= 0x2060 && <= 0x206f:
      return _Kind.bn;
    case 0x200f:
      return _Kind.r;
    case < 0x80:
      return _Kind.on;
  }
  final char = String.fromCharCode(code);
  if (_mark.hasMatch(char)) return _Kind.nsm;
  return switch (code) {
    >= 0x590 && < 0x600 || >= 0x7c0 && < 0x860 => _Kind.r,
    >= 0x600 && < 0x700 => _arabic(code),
    >= 0x700 && < 0x900 => _Kind.al,
    >= 0xfb1d && < 0xfb50 => _Kind.r,
    >= 0xfb50 && < 0xfe00 || >= 0xfe70 && < 0xff00 => _Kind.al,
    >= 0x10800 && < 0x11000 || >= 0x1e800 && < 0x1ee00 => _Kind.r,
    >= 0x1ee00 && < 0x1ef00 => _Kind.al,
    _ => _letter.hasMatch(char) ? _Kind.l : _Kind.on,
  };
}

final class _Item {
  _Item(this.kind, {this.code = 0, this.piece = -1, this.at = 0, this.inner});

  final _Kind kind;
  final int code;
  final int piece;
  final int at;
  final _Sequence? inner;
}

final class _Sequence {
  _Sequence(this.back);

  final bool? back;
  final items = <_Item>[];

  bool get turns => back ?? _leaning ?? false;

  bool? get _leaning {
    for (final item in items) {
      switch (item.kind) {
        case _Kind.l:
          return false;
        case _Kind.r || _Kind.al:
          return true;
        default:
      }
    }
    return null;
  }
}

final class Levels {
  Levels._(this._pieces)
    : _held = [for (final piece in _pieces) Uint8List(piece.text.length)],
      _backs = [for (final piece in _pieces) Uint8List(piece.text.length)];

  static Levels? of(List<Piece> pieces, CssStyle base) {
    final turns =
        base.rtl ||
        pieces.any(
          (piece) =>
              piece.kind == PieceKind.text && _turning.hasMatch(piece.text) ||
              piece.kind == PieceKind.open && piece.style.rtl,
        );
    return turns ? (Levels._(pieces).._read(base)) : null;
  }

  final List<Piece> _pieces;
  final List<Uint8List> _held;
  final List<Uint8List> _backs;

  int at(int piece, int offset) => _held[piece][offset];

  bool back(int piece, int offset) => _backs[piece][offset] == 1;

  static bool? _way(CssStyle style) =>
      style.str('unicode-bidi') == 'plaintext' ? null : style.rtl;

  void _read(CssStyle base) {
    var open = [_Sequence(_way(base))];
    void add(_Item item) => open.last.items.add(item);
    void enter(CssStyle style) {
      final inner = _Sequence(_way(style));
      final embeds = style.str('unicode-bidi') == 'embed';
      final strong = style.rtl ? _Kind.r : _Kind.l;
      add(_Item(embeds ? strong : _Kind.on, inner: inner));
      open.add(inner);
    }

    final styles = <CssStyle>[];
    for (final (index, piece) in _pieces.indexed) {
      final style = piece.style;
      final apart = (style.map['unicode-bidi'] ?? 'normal') != 'normal';
      switch (piece.kind) {
        case PieceKind.open when apart:
          styles.add(style);
          enter(style);
        case PieceKind.close when apart:
          if (styles.isEmpty) continue;
          styles.removeLast();
          open.removeLast();
        case PieceKind.atomic:
          add(_Item(_Kind.on, piece: index));
        case PieceKind.text:
          var at = 0;
          for (final code in piece.text.runes) {
            add(_Item(_kindOf(code), code: code, piece: index, at: at));
            at += code > 0xffff ? 2 : 1;
            if (code != 0x0a) continue;
            _finish(open.first);
            open = [_Sequence(_way(base))];
            styles.forEach(enter);
          }
        default:
      }
    }
    _finish(open.first);
  }

  void _finish(_Sequence whole) {
    final back = whole.turns;
    _resolve(whole, back ? 1 : 0, back);
  }

  void _resolve(_Sequence sequence, int level, bool back) {
    final items = sequence.items;
    final kinds = _Resolver(items, level.isOdd ? _Kind.r : _Kind.l).resolved();
    for (final (index, item) in items.indexed) {
      if (item.inner case final inner?) {
        final next = inner.turns == level.isEven ? level + 1 : level + 2;
        _resolve(inner, next, back);
        continue;
      }
      final own = switch (kinds[index]) {
        _Kind.b || _Kind.s => back ? 1 : 0,
        _Kind.l => level.isOdd ? level + 1 : level,
        _Kind.r => level.isOdd ? level : level + 1,
        _ => level.isOdd ? level + 1 : level + 2,
      };
      _held[item.piece][item.at] = own;
      _backs[item.piece][item.at] = back ? 1 : 0;
    }
  }
}

final class _Resolver {
  _Resolver(this.items, this.own)
    : kinds = [for (final item in items) item.kind];

  final List<_Item> items;
  final _Kind own;
  final List<_Kind> kinds;

  List<_Kind> resolved() {
    _weak();
    _numbers();
    _paired();
    _neutral();
    return kinds;
  }

  void _weak() {
    var (before, strong) = (own, own);
    for (var at = 0; at < kinds.length; at++) {
      final loose = kinds[at] == _Kind.nsm || kinds[at] == _Kind.bn;
      if (loose) kinds[at] = before;
      switch (kinds[at]) {
        case _Kind.l || _Kind.r || _Kind.al:
          strong = kinds[at];
        case _Kind.en when strong == _Kind.al:
          kinds[at] = _Kind.an;
        default:
      }
      before = items[at].inner != null ? _Kind.on : kinds[at];
    }
  }

  void _numbers() {
    _Kind? kind(int at) => kinds.elementAtOrNull(at);
    for (var at = 0; at < kinds.length; at++) {
      if (kinds[at] == _Kind.al) kinds[at] = _Kind.r;
      if (at == 0 || kinds[at - 1] != kind(at + 1)) continue;
      final around = kinds[at - 1];
      final joins =
          around == _Kind.en &&
              (kinds[at] == _Kind.es || kinds[at] == _Kind.cs) ||
          around == _Kind.an && kinds[at] == _Kind.cs;
      if (joins) kinds[at] = around;
    }
    for (var at = 0; at < kinds.length; at++) {
      if (kinds[at] != _Kind.et) continue;
      final start = at;
      while (kind(at) == _Kind.et) {
        at++;
      }
      final joins =
          start > 0 && kinds[start - 1] == _Kind.en || kind(at) == _Kind.en;
      if (joins) kinds.fillRange(start, at, _Kind.en);
    }
    var strong = own;
    for (var at = 0; at < kinds.length; at++) {
      switch (kinds[at]) {
        case _Kind.l || _Kind.r:
          strong = kinds[at];
        case _Kind.es || _Kind.et || _Kind.cs:
          kinds[at] = _Kind.on;
        case _Kind.en when strong == _Kind.l:
          kinds[at] = _Kind.l;
        default:
      }
    }
  }

  static _Kind? _strong(_Kind kind) => switch (kind) {
    _Kind.l => _Kind.l,
    _Kind.r || _Kind.en || _Kind.an => _Kind.r,
    _ => null,
  };

  List<(int, int)> _pairs() {
    final (open, pairs) = (<(int, int)>[], <(int, int)>[]);
    for (final (at, item) in items.indexed) {
      if (kinds[at] != _Kind.on) continue;
      if (_brackets[item.code] case final closing?) {
        if (open.length == 63) break;
        open.add((closing, at));
        continue;
      }
      final match = open.lastIndexWhere((held) => held.$1 == item.code);
      if (match < 0) continue;
      pairs.add((open[match].$2, at));
      open.length = match;
    }
    return pairs..sort((a, b) => a.$1.compareTo(b.$1));
  }

  void _paired() {
    for (final (first, last) in _pairs()) {
      _Kind? found;
      for (var at = first + 1; at < last && found != own; at++) {
        found = _strong(kinds[at]) ?? found;
      }
      if (found == null) continue;
      if (found != own) {
        var before = own;
        for (var at = first - 1; at >= 0; at--) {
          if (_strong(kinds[at]) case final strong?) {
            before = strong;
            break;
          }
        }
        if (before != found) found = own;
      }
      kinds[first] = kinds[last] = found;
    }
  }

  void _neutral() {
    var before = own;
    for (var at = 0; at < kinds.length; at++) {
      if (_strong(kinds[at]) case final strong?) {
        before = strong;
        continue;
      }
      final start = at;
      while (at < kinds.length && _strong(kinds[at]) == null) {
        at++;
      }
      final after = at < kinds.length ? _strong(kinds[at])! : own;
      for (var index = start; index < at; index++) {
        if (kinds[index] == _Kind.b || kinds[index] == _Kind.s) continue;
        kinds[index] = before == after ? before : own;
      }
      before = after;
    }
  }
}
