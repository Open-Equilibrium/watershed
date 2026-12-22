import 'css_box.dart';
import 'css_inline.dart';

typedef Act = ({int piece, Unit? unit, bool enters, bool edge, bool back});

final class _Atom {
  _Atom(this.unit, this.level, this.within);

  final Unit? unit;
  int level;
  final List<int> within;
}

final class _Seen {
  bool opens = false;
  bool closes = false;
  int first = -1;
  int last = -1;
}

final class TurnedLine {
  TurnedLine(this.pieces, this.line, List<int> held) : _open = [...held] {
    for (final piece in held) {
      _seen[piece] = _Seen();
    }
    _read();
    _order();
    _walk();
  }

  final List<Piece> pieces;
  final Line line;
  final List<int> _open;
  final _atoms = <_Atom>[];
  final _seen = <int, _Seen>{};
  final acts = <Act>[];

  List<int> get held => _open;

  int get _base => line.back ? 1 : 0;

  void _add(Unit? unit, [int? level]) => _atoms.add(
    _Atom(unit, level ?? _atoms.lastOrNull?.level ?? _base, [..._open]),
  );

  bool _bare(int piece) => !_atoms.any((atom) => atom.within.contains(piece));

  void _read() {
    for (final unit in line.units) {
      final piece = pieces[unit.piece];
      switch (piece.kind) {
        case PieceKind.open:
          _open.add(unit.piece);
          _seen[unit.piece] = _Seen()..opens = piece.edge;
        case PieceKind.close:
          final open = _open.last;
          if (_bare(open)) _add(null);
          _seen[open]!.closes = piece.edge;
          _open.removeLast();
        case PieceKind.spot || PieceKind.float:
          _add(unit);
        case PieceKind.text || PieceKind.atomic:
          _add(unit, unit.level);
      }
    }
    if (_open.isNotEmpty && _bare(_open.last)) _add(null);
  }

  bool _blank(_Atom atom) {
    final unit = atom.unit;
    if (unit == null) return true;
    final piece = pieces[unit.piece];
    if (piece.kind != PieceKind.text) return piece.kind != PieceKind.atomic;
    return piece.text.substring(unit.from, unit.to).trim().isEmpty;
  }

  void _order() {
    for (final atom in _atoms.reversed) {
      if (!_blank(atom)) break;
      atom.level = _base;
    }
    for (var at = _atoms.length - 2; at >= 0; at--) {
      final (atom, next) = (_atoms[at], _atoms[at + 1]);
      final spot =
          atom.unit != null && pieces[atom.unit!.piece].kind == PieceKind.spot;
      if (spot && next.level < atom.level) atom.level = next.level;
    }
    final levels = _atoms.map((atom) => atom.level);
    final most = levels.fold(0, (most, level) => level > most ? level : most);
    for (var level = most; level > 0; level--) {
      for (var at = 0; at < _atoms.length; at++) {
        final start = at;
        while (at < _atoms.length && _atoms[at].level >= level) {
          at++;
        }
        if (at - start < 2) continue;
        final turned = _atoms.sublist(start, at).reversed.toList();
        _atoms.setRange(start, at, turned);
      }
    }
  }

  void _walk() {
    for (final (index, atom) in _atoms.indexed) {
      for (final piece in atom.within) {
        final seen = _seen[piece]!;
        if (seen.first < 0) seen.first = index;
        seen.last = index;
      }
    }
    final open = <int>[];
    void leave(int until, int index) {
      while (open.length > until) {
        final piece = open.removeLast();
        final seen = _seen[piece]!;
        final ends = pieces[piece].style.rtl ? seen.opens : seen.closes;
        acts.add((
          piece: piece,
          unit: null,
          enters: false,
          edge: index > seen.last && ends,
          back: false,
        ));
      }
    }

    for (final (index, atom) in _atoms.indexed) {
      final within = atom.within;
      var same = 0;
      while (same < open.length &&
          same < within.length &&
          open[same] == within[same]) {
        same++;
      }
      leave(same, index);
      for (final piece in within.skip(same)) {
        final seen = _seen[piece]!;
        final starts = pieces[piece].style.rtl ? seen.closes : seen.opens;
        final edge = index == seen.first && starts;
        acts.add((
          piece: piece,
          unit: null,
          enters: true,
          edge: edge,
          back: false,
        ));
        open.add(piece);
      }
      if (atom.unit case final unit?) {
        acts.add((
          piece: unit.piece,
          unit: unit,
          enters: false,
          edge: false,
          back: atom.level.isOdd,
        ));
      }
    }
    leave(0, _atoms.length);
  }
}
