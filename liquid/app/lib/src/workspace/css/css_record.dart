import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_border.dart';
import 'css_box.dart';
import 'css_content.dart';

typedef BoxClip = (Box, Offset);

sealed class Entry {}

final class Drawn extends Entry {
  Drawn(this.picture);

  final ui.Picture picture;
}

final class Live extends Entry {
  Live(this.box, this.at, this.clips);

  final Box box;
  final Offset at;
  final List<BoxClip> clips;
}

typedef Record = ({List<Entry> self, List<Entry> flow});

Record recordOf(Box box, ContentPainter content) {
  final self = _Recorder(content).._self(Offset.zero, box);
  final flow = _Recorder(content).._inside(Offset.zero, box);
  return (self: self._ended(), flow: flow._ended());
}

final class _Recorder {
  _Recorder(this._content);

  final ContentPainter _content;
  final _entries = <Entry>[];
  final _clips = <BoxClip>[];
  ui.PictureRecorder? _open;
  Canvas? _canvas;

  Canvas get _surface {
    if (_canvas case final canvas?) return canvas;
    final canvas = _canvas = Canvas(_open = ui.PictureRecorder());
    for (final (box, at) in _clips) {
      canvas
        ..save()
        ..clipRRect(innerShape(box, at));
    }
    return canvas;
  }

  void _push(Box box, Offset at) {
    _clips.add((box, at));
    _canvas
      ?..save()
      ..clipRRect(innerShape(box, at));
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

  void _self(Offset at, Box box) {
    if (!box.style.visible) return;
    if (_separate(box)) {
      _cut();
      _entries.add(Live(box, at, [..._clips]));
      return;
    }
    _content.content(_surface, at, box);
  }

  void _inside(Offset at, Box box) {
    final children = box.children;
    if (children.isEmpty || box.tag == 'svg' || box.tag == 'img') return;
    if (box.clips) _push(box, at);
    final start = at - box.scroll;
    for (final child in children) {
      if (child.layered) continue;
      _self(start + child.pos, child);
      _inside(start + child.pos, child);
    }
    if (box.clips) _pop();
    if (box.clips && !box.layered) _content.bars(_surface, at, box);
  }
}

bool _separate(Box box) =>
    box.isWidget ||
    box.canvas != null ||
    box.motion != null &&
        (box.motion!.running || box.motion!.touched.isNotEmpty) &&
        !box.layered ||
    box.tag == 'svg' && box.all.any((shape) => shape.motion != null);
