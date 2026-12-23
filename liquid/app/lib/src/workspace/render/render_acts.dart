import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

import '../app_view.dart';
import '../css/css_box.dart';
import '../css/css_file_types.dart';
import '../css/css_files.dart';
import '../css/css_view.dart';
import '../css/css_words.dart';
import 'render_fill.dart';
import 'render_keys.dart';

const _mouse = PointerDeviceKind.mouse;
const _longestWait = 10.0;
const _mostPresses = 100;
const _repeats = 50;
const _asks = 60;
const _above = 200.0;
const _steps =
    'click:Label, hover:Label, type:Label>text, key:Enter, key:ArrowLeft*3, '
    'key:Shift+ArrowLeft, hold:ArrowLeft>0.5, drag:Label>40,0, scroll:300, scroll:Label>200, file:Label>path or wait:1';

typedef Pause = Future<void> Function(Duration time);

Future<void> pauseForReal(Duration time) async {
  await Future<void>.delayed(time);
  await WidgetsBinding.instance.endOfFrame;
}

final class RenderActs {
  RenderActs(
    this.view,
    this.page, {
    this.pause = pauseForReal,
    Queue<Uint8List>? given,
  }) : _files = given ?? Queue(),
       _app = view.widget.app;

  final AppView _app;
  final Queue<Uint8List> _files;
  final CssViewState view;
  final ScrollController page;
  final Pause pause;

  Future<void> _rest(int ms) => pause(Duration(milliseconds: ms));

  Future<void> act(String step) async {
    try {
      await _act(step);
    } on Object {
      if (_app.error case final error?) throw 'The App failed: $error';
      rethrow;
    }
  }

  Future<void> _act(String step) async {
    final at = step.indexOf(':');
    final arg = step.substring(at + 1);
    switch (at < 0 ? '' : step.substring(0, at)) {
      case 'wait':
        await _rest((_number(arg, _longestWait) * 1000).round());
      case 'key':
        final [name, ...times] = arg.split('*');
        final key = HeldKey(name);
        final count = times.isEmpty ? 1 : _number(times.first, _mostPresses);
        for (var i = 0; i < count; i++) {
          key
            ..down()
            ..up();
          await _rest(40);
        }
      case 'hold':
        final (name, time) = _given(arg);
        final key = HeldKey(name);
        final times = _number(time, _longestWait) * 1000 ~/ _repeats;
        key.down();
        for (var i = 0; i < times; i++) {
          await _rest(_repeats);
          key.again();
        }
        key.up();
        await _rest(40);
      case 'hover':
        _hover(await _shownAt(arg));
        await _rest(150);
      case 'click':
        _click(await _shownAt(arg));
        await _rest(150);
      case 'drag':
        final (label, by) = _given(arg);
        final way = by.split(',').map((part) => _number(part, 1e4)).toList();
        if (way.length != 2) throw 'Write “drag:Label>dx,dy”, not “$step”.';
        await _drag(await _shownAt(label), Offset(way[0], way[1]));
        await _rest(150);
      case 'scroll' when arg.contains('>'):
        final (label, by) = _given(arg);
        final at = await _shownAt(label);
        _hover(at);
        final delta = Offset(0, _number(by, 1e6));
        _send(
          PointerScrollEvent(position: at, kind: _mouse, scrollDelta: delta),
        );
        await _rest(150);
      case 'scroll':
        final wanted = _number(arg, 1e6);
        page.jumpTo(wanted.clamp(0, page.position.maxScrollExtent));
        await _rest(150);
      case 'type':
        final (label, text) = _given(arg);
        final at = await _shownAt(label);
        final box = boxOf(view, label);
        if (!fill(view.input, box, text)) {
          _click(at);
          if (view.input.labelled(box) case final field?) {
            view.input.focusOf(field).requestFocus();
          }
          await _rest(100);
          typeText(text);
        }
        await _rest(150);
      case 'file':
        final [label, ...names] = arg.split('>');
        if (names.length > _files.length) {
          throw 'Write “file:Label>path”, not “$step”.';
        }
        await _choose(label, [
          for (final name in names) GivenFile(name, _files.removeFirst()),
        ]);
        await _rest(150);
      default:
        throw 'Unknown step: $step. Write $_steps.';
    }
  }

  Future<void> _choose(String label, List<GivenFile> files) async {
    final (usual, answer) = (fileDialog, Completer<String?>());
    fileDialog = (types, {required many}) async {
      final other = files.where((file) => !takes(types, file.path)).firstOrNull;
      final wrong = switch (other) {
        _ when files.length > 1 && !many => '“$label” takes one file.',
        null => null,
        final file => '“$label” does not take “${file.path}”.',
      };
      answer.complete(wrong);
      return wrong == null ? files : const [];
    };
    try {
      _click(await _shownAt(label));
      for (var i = 0; i < _asks && !answer.isCompleted; i++) {
        await _rest(_repeats);
      }
      if (!answer.isCompleted) throw 'A click on “$label” asks for no file.';
      if (await answer.future case final wrong?) throw wrong;
    } finally {
      fileDialog = usual;
    }
  }

  double _number(String text, num most) {
    final value = double.tryParse(text.trim());
    if (value == null || !(value.abs() <= most)) {
      throw '“$text” is no number up to $most.';
    }
    return value;
  }

  (String, String) _given(String arg) {
    final at = arg.lastIndexOf('>');
    if (at < 0) throw 'Write “Label>value”, not “$arg”.';
    return (arg.substring(0, at), arg.substring(at + 1));
  }

  Future<Offset> _shownAt(String label) async {
    final box = boxOf(view, label);
    Offset place() => (view.context.findRenderObject()! as RenderBox)
        .localToGlobal(view.elements.place(view.input.now(box)).center);
    final wanted = page.offset + place().dy - _above;
    page.jumpTo(wanted.clamp(0, page.position.maxScrollExtent));
    await _rest(0);
    return place();
  }

  Future<void> _drag(Offset from, Offset by) async {
    const steps = 12;
    _hover(from);
    _press(from);
    for (var step = 1; step <= steps; step++) {
      await _rest(0);
      _send(
        PointerMoveEvent(
          position: from + by * (step / steps),
          delta: by / steps.toDouble(),
          kind: _mouse,
          buttons: kPrimaryButton,
        ),
      );
    }
    await _rest(0);
    _send(PointerUpEvent(position: from + by, kind: _mouse));
  }
}

String _plain(String words) =>
    words.toLowerCase().replaceAll(RegExp(r'\s+'), ' ').trim();

Map<Box, String> _inlineWords(Iterable<Box> texts) {
  final words = Map<Box, String>.identity();
  for (final text in texts) {
    final open = <Box>{};
    for (final piece in text.pieces!) {
      if (piece.kind == PieceKind.open) open.add(piece.host);
      if (piece.kind == PieceKind.close) open.remove(piece.host);
      final said = piece.holds ? wordsOf(piece.host) : piece.text;
      for (final box in open) {
        words[box] = '${words[box] ?? ''}$said';
      }
    }
  }
  return words.map((box, said) => MapEntry(box, said.trim()));
}

Box boxOf(CssViewState view, String wanted) {
  bool acts(Box box) =>
      view.input.focusable(box) || box.handler('onPointerDown') != null;
  final every = view.scene.root!.all.toList();
  final all = every.where((box) => !box.isText).toList();
  final inSentences = _inlineWords(every.where((box) => box.isText));
  String called(Box box) => switch (labelOf(box)) {
    '' => inSentences[box] ?? '',
    final label => label,
  };
  Box? named(bool Function(String said) fits) {
    final found = all.where((box) => fits(_plain(called(box)))).toList();
    return found.reversed.where(acts).firstOrNull ?? found.reversed.firstOrNull;
  }

  final words = _plain(wanted);
  final box = RegExp(r'^\.\d{1,4}$').hasMatch(wanted)
      ? all.where(acts).elementAtOrNull(int.parse(wanted.substring(1)))
      : named((said) => said == words) ??
            named((said) => said.startsWith(words)) ??
            named((said) => said.contains(words));
  if (box == null) {
    final names = {
      for (final box in all.where(acts))
        if (called(box) case final name when name.isNotEmpty) '“$name”',
    };
    throw 'No element is called “$wanted”. These react: ${names.join(', ')}.';
  }
  return box;
}

void _send(PointerEvent event) =>
    GestureBinding.instance.handlePointerEvent(event);

void _hover(Offset at) => _send(PointerHoverEvent(position: at, kind: _mouse));

void _press(Offset at) => _send(
  PointerDownEvent(position: at, kind: _mouse, buttons: kPrimaryButton),
);

void _click(Offset at) {
  _hover(at);
  _press(at);
  _send(PointerUpEvent(position: at, kind: _mouse));
}
