import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_content.dart';
import 'css_upright.dart';

typedef BoxClip = (Box, Offset);

sealed class Entry {}

final class Drawn extends Entry {
  Drawn(this.picture);

  final ui.Picture picture;
}

final class Live extends Entry {
  Live(this.box, this.at, this.clips, {this.back = false, this.front = false});

  final Box box;
  final Offset at;
  final List<BoxClip> clips;
  final bool back;
  final bool front;
}

typedef Record = ({List<Entry> self, List<Entry> flow, Upright? space});

Record recordOf(Box box, ContentPainter content, Matrix4 place) {
  final ink = content.ink..under = place;
  final (self, flow) = (_Recorder(content), _Recorder(content));
  if (box.strip case final text?) {
    flow._strip(text, box);
  } else {
    self._back(Offset.zero, box);
    flow._whole(Offset.zero, box);
  }
  return (self: self._ended(), flow: flow._ended(), space: ink.leave());
}

final class _Recorder {
  _Recorder(this._content);

  final ContentPainter _content;
  final _entries = <Entry>[];
  final _clips = <BoxClip>[];
  final _outlined = <(Box, Offset, List<BoxClip>)>[];
  ui.PictureRecorder? _open;
  Canvas? _canvas;

  Canvas get _surface {
    if (_canvas case final canvas?) return canvas;
    final canvas = _canvas = Canvas(_open = ui.PictureRecorder());
    for (final (box, at) in _clips) {
      canvas
        ..save()
        ..clipRRect(clipShape(box, at));
    }
    return canvas;
  }

  void _push(Box box, Offset at) {
    _clips.add((box, at));
    _canvas
      ?..save()
      ..clipRRect(clipShape(box, at));
  }

  void _pop() {
    _clips.removeLast();
    _canvas?.restore();
  }

  void _cut() {
    if (_open case final open?) {
      _entries.add(Drawn(open.endRecording()));
      _open = null;
      _canvas = null;
    }
  }

  List<Entry> _ended() {
    _cut();
    return _entries;
  }

  void _back(Offset at, Box box) {
    if (box.isText || !box.style.visible) return;
    if (outlined(box.style)) _outlined.add((box, at, [..._clips]));
    if (_separate(box)) {
      _cut();
      _entries.add(Live(box, at, [..._clips], back: true));
      return;
    }
    _content.back(_surface, at, box);
  }

  void _front(Offset at, Box box) {
    if (!box.isText && !box.style.visible) return;
    if (_separate(box)) {
      _cut();
      _entries.add(Live(box, at, [..._clips], front: true));
      return;
    }
    if (box.isText ||
        _painted.contains(box.tag) ||
        box.marked ||
        box.handle != null) {
      _content.content(_surface, at, box);
    }
    if (_ringed(box, null)) _outlined.add((box, at, [..._clips]));
  }

  bool _ringed(Box text, Box? run) => text.inlines.any(
    (inline) => identical(inline.around, run) && outlined(inline.style),
  );

  void _strip(Box text, Box run) {
    _content.words(_surface, text, run);
    for (final child in text.children) {
      if (child.layered || !identical(child.run, run)) continue;
      _inline(child.pos - run.pos, child);
    }
    if (_ringed(text, run)) _outlined.add((run, Offset.zero, const []));
    _rings();
  }

  void _whole(Offset at, Box box) {
    _blocks(at, box);
    _front(at, box);
    _inside(at, box, _inline);
    if (box.clips && !box.layered) _content.bars(_surface, at, box);
    if (box.layered) _outlined.add((box, at, const []));
    _rings();
  }

  void _rings() {
    for (final (box, at, clips) in _outlined) {
      final canvas = _surface..save();
      for (final (box, at) in clips) {
        canvas.clipRRect(clipShape(box, at));
      }
      _content.outline(canvas, at, box);
      canvas.restore();
    }
  }

  void _inside(Offset at, Box box, void Function(Offset at, Box box) visit) {
    if (box.children.isEmpty || box.tag == 'svg' || box.tag == 'img') return;
    if (box.clips) _push(box, at);
    final start = at - box.scroll;
    for (final child in box.children) {
      if (child.layered || child.run != null) continue;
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
    if (box.grid != null) _content.grid(_surface, at, box);
  }

  void _inline(Offset at, Box box) {
    if (box.alone) _back(at, box);
    if (box.alone) _blocks(at, box);
    _front(at, box);
    _inside(at, box, _inline);
    if (box.clips) _content.bars(_surface, at, box);
  }
}

const _painted = {'svg', 'img', 'canvas', 'progress', 'meter', markerTag};

bool _separate(Box box) =>
    box.isWidget ||
    box.canvas != null ||
    box.motion != null &&
        (box.motion!.running || box.motion!.touched.isNotEmpty) &&
        !box.layered ||
    box.tag == 'svg' && box.all.any((shape) => shape.motion != null);
