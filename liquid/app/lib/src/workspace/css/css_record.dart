import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_content.dart';
import 'css_metered.dart';
import 'css_seen.dart';
import 'css_upright.dart';

typedef BoxClip = (Box, Offset);

sealed class Entry();

final class Drawn(final ui.Picture picture) extends Entry;

final class Live(
  final Box box,
  final Offset at,
  final List<BoxClip> clips, {
  final bool back = false,
  final bool front = false,
}) extends Entry;

typedef Record = ({
  List<Entry> self,
  List<Entry> flow,
  Upright? space,
  Rect? seen,
});

void release(Record? record) {
  if (record == null) return;
  for (final entry in record.self.followedBy(record.flow)) {
    if (entry case Drawn(:final picture)) picture.dispose();
  }
}

enum Part() {
  none,
  some,
  all,
}

final class Slice(final Box strip, final int column) {
  BoxClip get band => strip.columns!.band(column);

  bool starts(Box box) => strip.columns!.span(strip, box).$1 == column;

  Part of(Box box) {
    if (identical(box, strip)) return .all;
    final (first, last) = strip.columns!.span(strip, box);
    return switch (first <= column && column <= last) {
      false => .none,
      true => first == last ? .all : .some,
    };
  }
}

Record recordOf(
  Box box,
  ContentPainter content,
  Matrix4 place, {
  Slice? slice,
  Rect? seen,
  bool full = false,
}) {
  final ink = content.ink..under = place;
  return ink.ahead(() {
    final self = _Recorder(content, box, slice, seen, full);
    final flow = _Recorder(content, box, slice, seen, full);
    return (
      self: self._made(() => self._back(.zero, box)),
      flow: flow._made(() => flow._whole(.zero, box)),
      space: ink.leave(),
      seen: seen,
    );
  });
}

final class _Recorder(
  final ContentPainter _content,
  final Box _owner,
  final Slice? _slice,
  var Rect? _seen,
  final bool _full,
) {
  final _outer = <Rect?>[];
  final _entries = <Entry>[];
  final _clips = <BoxClip>[];
  final _outlined = <(Box, Offset, List<BoxClip>)>[];
  Recording? _open;

  Canvas get _surface {
    if (_open case final open?) return open.canvas;
    final canvas = (_open = _content.ink.recording()).canvas;
    for (final (box, at) in _clips) {
      canvas
        ..save()
        ..clipRRect(clipShape(box, at));
    }
    return canvas;
  }

  void _push(Box box, Offset at) {
    _outer.add(_seen);
    if (!_full) _seen = cutTo(_seen, box, at);
    _clips.add((box, at));
    _open?.canvas
      ?..save()
      ..clipRRect(clipShape(box, at));
  }

  void _sliced(Box box, void Function() paint) {
    final slice = _slice;
    switch (slice?.of(box)) {
      case .none:
        return;
      case .some:
        final (band, at) = slice!.band;
        _push(band, at);
        paint();
        _pop();
      case .all || null:
        paint();
    }
  }

  void _pop() {
    _seen = _outer.removeLast();
    _clips.removeLast();
    _open?.canvas.restore();
  }

  void _cut() {
    if (_open case final open?) {
      _entries.add(Drawn(open.end()));
      _open = null;
    }
  }

  List<Entry> _made(void Function() draw) {
    try {
      draw();
    } on Spent {
      _clips.clear();
    }
    _cut();
    return _entries;
  }

  void _back(Offset at, Box box) => _sliced(box, () => _backed(at, box));

  void _backed(Offset at, Box box) {
    if (box.isText || box.flat || !box.visible) return;
    if (outlined(box.style)) _outlined.add((box, at, [..._clips]));
    if (_separate(box)) {
      _cut();
      _entries.add(Live(box, at, [..._clips], back: true));
      return;
    }
    _content.back(_surface, at, box);
  }

  void _front(Offset at, Box box) => _sliced(box, () => _fronted(at, box));

  void _fronted(Offset at, Box box) {
    if (!box.isText && box.tag != 'svg' && !box.visible) return;
    if (_separate(box)) {
      _cut();
      _entries.add(Live(box, at, [..._clips], front: true));
      return;
    }
    if (box.isText) {
      _content.words(_surface, at, box, _owner);
    } else if (_painted.contains(box.tag) || box.marked || box.handle != null) {
      _content.content(_surface, at, box);
    }
    if (box.isText &&
        box.inlines.any(
          (inline) => identical(inline.owner, _owner) && outlined(inline.style),
        )) {
      _outlined.add((box, at, [..._clips]));
    }
  }

  void _whole(Offset at, Box box) {
    _blocks(at, box);
    _floats(at, box);
    _front(at, box);
    _inside(at, box, _inline);
    if (box.clips && !box.layered) _content.bars(_surface, at, box);
    if (box.layered && !box.flat && box.visible) {
      _outlined.add((box, at, const []));
    }
    _outline(0);
  }

  void _outline(int from) {
    for (final (box, at, clips) in _outlined.skip(from)) {
      final canvas = _surface..save();
      for (final (box, at) in clips.skip(_clips.length)) {
        canvas.clipRRect(clipShape(box, at));
      }
      _content.outline(canvas, at, box, _owner);
      canvas.restore();
    }
    _outlined.length = from;
  }

  void _inside(Offset at, Box box, void Function(Offset at, Box box) visit) {
    final home = box.home;
    if (home.children.isEmpty || box.tag == 'svg' || box.tag == 'img') return;
    if (box.clips) _push(box, at);
    final start = box.flat
        ? at + home.global - home.scroll - box.global
        : at - box.scroll;
    for (final child in home.children) {
      if (child.layered || child.gone) continue;
      if (!child.isText && !identical(child.owner, _owner)) continue;
      if (unseen(child, start + child.pos, _seen)) continue;
      visit(start + child.pos, child);
    }
    if (box.clips) _pop();
  }

  void _blocks(Offset at, Box box) {
    _inside(at, box, (at, child) {
      if (child.isText || child.alone) return;
      _back(at, child);
      _blocks(at, child);
    });
    if (box.grid != null && box.visible) {
      if (box.clips) _push(box, at);
      _sliced(box, () => _content.grid(_surface, at, box));
      if (box.clips) _pop();
    }
  }

  void _floats(Offset at, Box box) => _inside(at, box, (at, child) {
    if (child.base.floats) {
      _within(at, child);
    } else if (child.isText || !child.alone) {
      _floats(at, child);
    }
  });

  void _inline(Offset at, Box box) {
    if (box.base.floats) return;
    if (box.alone) {
      _within(at, box);
    } else {
      _ahead(at, box);
    }
  }

  void _within(Offset at, Box box) {
    final before = _outlined.length;
    _back(at, box);
    _blocks(at, box);
    _floats(at, box);
    _ahead(at, box);
    _outline(before);
  }

  void _ahead(Offset at, Box box) {
    _front(at, box);
    _inside(at, box, _inline);
    if (box.clips) _sliced(box, () => _content.bars(_surface, at, box));
  }
}

const _painted = {'svg', 'img', 'canvas', markerTag};

bool _separate(Box box) =>
    box.isField ||
    box.canvas != null ||
    box.motion != null &&
        (box.motion!.running || box.motion!.touched.isNotEmpty) &&
        !box.layered ||
    box.tag == 'svg' && box.all.any((shape) => shape.motion != null);
