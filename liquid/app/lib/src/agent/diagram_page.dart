import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import '../text.dart';
import 'formula_picture.dart';
import 'sealed_engine.dart';

const _limit = Duration(seconds: 10);
const _rest = Duration(seconds: 30);
const _kept = 64;
const _longestMessage = 1000;
const longestDiagram = 50000;
const _policy = "img-src data:; style-src 'unsafe-inline'; ";

@immutable
class const DiagramWish({
  required final String source,
  required final double room,
  required final double density,
  required final ({String text, String code}) fonts,
  required final Map<String, String> colors,
  final bool large = false,
}) {
  DiagramWish enlarged() => DiagramWish(
    source: source,
    room: room,
    density: density,
    fonts: fonts,
    colors: colors,
    large: true,
  );

  EngineMessage get told => {
    'source': source,
    'room': room,
    'density': density,
    'font': fonts.text,
    'mono': fonts.code,
    'colors': colors,
    'large': large,
  };

  String get key => jsonEncode(told);

  String get anyRoom => jsonEncode({...told, 'room': null});
}

sealed class Diagram();

class DrawnDiagram(EngineMessage said) extends Diagram {
  this
    : image = base64Decode(said['image']! as String),
      width = (said['width']! as num).toDouble(),
      height = (said['height']! as num).toDouble(),
      natural = (said['natural']! as num).toDouble(),
      fixed = said['fixed']! as bool;

  final Uint8List image;
  final double width;
  final double height;
  final double natural;
  final bool fixed;
}

class UndrawnDiagram(final String message, {final bool again = false})
    extends Diagram;

class _Held(final VoidCallback _onLeft) extends ValueNotifier<Diagram?> {
  this : super(null);

  bool get wanted => hasListeners;

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!wanted && value == null) scheduleMicrotask(_onLeft);
  }
}

class const _Unwanted() implements Exception;

class DiagramPage() {
  static var shared = DiagramPage();

  static final tooLarge = UndrawnDiagram('The diagram is too large to show.');
  static final _failed = UndrawnDiagram(
    'The diagram renderer failed to load.',
    again: true,
  );

  final _held = <String, _Held>{};
  final _waiting = Queue<(DiagramWish, _Held)>();
  SealedEngine? _engine;
  Completer<EngineMessage>? _answer;
  var _over = Completer<Never>();
  _Held? _current;
  Timer? _idle;
  var _drawing = false;

  ValueListenable<Diagram?> draw(DiagramWish wish) {
    if (wish.source.length > longestDiagram) return ValueNotifier(tooLarge);
    if (_reuse(wish.anyRoom) case final held?) {
      if (held.value case DrawnDiagram(:final natural)
          when natural <= wish.room) {
        return held;
      }
    }
    if (_reuse(wish.key) case final held?) return held;
    final held = _held[wish.key] = _Held(_endUnwanted);
    while (_held.length > _kept) {
      _held.remove(_held.keys.first);
    }
    _waiting.add((wish, held));
    if (!_drawing) {
      _drawing = true;
      _idle?.cancel();
      scheduleMicrotask(_work);
    }
    return held;
  }

  void close() {
    _idle?.cancel();
    _engine?.close();
    _engine = null;
  }

  _Held? _reuse(String key) {
    final held = _held.remove(key);
    return held == null ? null : _held[key] = held;
  }

  void _forget(_Held held) => _held.removeWhere((_, each) => each == held);

  void _endUnwanted() {
    final current = _current;
    if (current == null || current.wanted || _over.isCompleted) return;
    if (_waiting.any((each) => each.$2.wanted)) return;
    _forget(current);
    _over.completeError(const _Unwanted());
  }

  Future<void> _work() async {
    while (_waiting.isNotEmpty) {
      final (wish, held) = _waiting.removeFirst();
      if (!held.wanted) {
        _forget(held);
        continue;
      }
      _current = held;
      final drawn = await _drawn(wish);
      _current = null;
      switch (drawn) {
        case DrawnDiagram(:final natural) when natural <= wish.room:
          _held[wish.anyRoom] = held;
        case UndrawnDiagram(again: true):
          _forget(held);
        default:
      }
      held.value = drawn;
    }
    _drawing = false;
    if (_engine != null) _idle = Timer(_rest, close);
  }

  Future<Diagram> _drawn(DiagramWish wish) async {
    if (!SealedEngine.draws) return UndrawnDiagram(notOnLinux);
    final over = _over = Completer<Never>()..future.ignore();
    final limit = Timer(
      _limit,
      () => over.completeError(TimeoutException(null)),
    );
    Future<T> inTime<T>(Future<T> step) => .any([step, over.future]);
    try {
      _engine ??= _start(await inTime(_document()));
      var said = await inTime(_ask(wish.told));
      if (said['wanted'] case final List<Object?> wanted) {
        final pictures = FormulaPictures();
        final formulas = <String, Object>{};
        for (final each in wanted.cast<EngineMessage>()) {
          final picture = await inTime(
            pictures.draw(
              each['tex']! as String,
              (each['size']! as num).toDouble(),
            ),
          );
          if (picture != null) formulas[each['key']! as String] = picture;
        }
        said = await inTime(_ask({...wish.told, 'formulas': formulas}));
      }
      switch (said) {
        case {'gone': 'preview-too-large'}:
          close();
          return tooLarge;
        case {'gone': 'wayland'}:
          close();
          return UndrawnDiagram(waylandRequired);
        case {'gone': _}:
          close();
          return _failed;
        case {'message': final String message}:
          final again = said['again'] == true;
          if (again) close();
          return UndrawnDiagram(
            message.substring(0, math.min(message.length, _longestMessage)),
            again: again,
          );
      }
      final drawn = DrawnDiagram(said);
      final shown = drawn.width > 0 && drawn.height > 0;
      return shown && drawn.image.isNotEmpty ? drawn : _failed;
    } on FormulasTooLarge {
      return UndrawnDiagram('Its formulas are too large to show.');
    } on TimeoutException {
      close();
      return UndrawnDiagram('The diagram took too long to draw.', again: true);
    } on Object {
      close();
      return _failed;
    } finally {
      limit.cancel();
    }
  }

  Future<EngineMessage> _ask(EngineMessage wish) {
    final answer = _answer = Completer();
    _engine!.call('draw', [wish]);
    return answer.future;
  }

  void _said(EngineMessage said) {
    final answer = _answer;
    if (answer != null && !answer.isCompleted) return answer.complete(said);
    if (said.containsKey('gone')) close();
  }

  Future<String> _document() => sealedEngineDocument(
    scripts: const ['pele', 'mermaid'],
    start: 'startDiagrams',
    options: const {},
    policy: _policy,
  );

  SealedEngine _start(String document) => .start(
    document,
    onMessage: _said,
    onGone: (code) => _said({'gone': code}),
  );
}
