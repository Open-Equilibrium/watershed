import 'dart:async';
import 'dart:collection';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'formula_picture.dart';
import 'sealed_engine.dart';

const _limit = Duration(seconds: 10);
const _rest = Duration(seconds: 30);
const _kept = 64;
const _policy = "img-src data:; style-src 'unsafe-inline'; ";

@immutable
class DiagramWish {
  const DiagramWish({
    required this.source,
    required this.room,
    required this.density,
    required this.fonts,
    required this.colors,
    this.large = false,
  });

  final String source;
  final double room;
  final double density;
  final ({String text, String code}) fonts;
  final Map<String, String> colors;
  final bool large;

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

sealed class Diagram {}

class DrawnDiagram extends Diagram {
  DrawnDiagram(EngineMessage said)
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

class UndrawnDiagram extends Diagram {
  UndrawnDiagram(this.message, {this.again = false});

  final String message;
  final bool again;
}

class DiagramPage {
  static var shared = DiagramPage();

  static final _failed = UndrawnDiagram(
    'The diagram renderer failed to load.',
    again: true,
  );

  final _held = <String, ValueNotifier<Diagram?>>{};
  final _waiting = Queue<(DiagramWish, ValueNotifier<Diagram?>)>();
  SealedEngine? _engine;
  Completer<EngineMessage>? _answer;
  Timer? _idle;
  var _drawing = false;

  ValueListenable<Diagram?> draw(DiagramWish wish) {
    if (_reuse(wish.anyRoom) case final held?) {
      if (held.value case DrawnDiagram(:final natural)
          when natural <= wish.room) {
        return held;
      }
    }
    if (_reuse(wish.key) case final held?) return held;
    final held = _held[wish.key] = ValueNotifier(null);
    while (_held.length > _kept) {
      _held.remove(_held.keys.first);
    }
    _waiting.add((wish, held));
    if (!_drawing) unawaited(_work());
    return held;
  }

  void forget(DiagramWish wish) => _held.remove(wish.key);

  void close() {
    _idle?.cancel();
    _engine?.close();
    _engine = null;
  }

  ValueNotifier<Diagram?>? _reuse(String key) {
    final held = _held.remove(key);
    return held == null ? null : _held[key] = held;
  }

  Future<void> _work() async {
    _drawing = true;
    _idle?.cancel();
    while (_waiting.isNotEmpty) {
      final (wish, held) = _waiting.removeFirst();
      final drawn = await _drawn(wish);
      if (drawn is DrawnDiagram && drawn.natural <= wish.room) {
        _held[wish.anyRoom] = held;
      }
      held.value = drawn;
    }
    _drawing = false;
    _idle = Timer(_rest, close);
  }

  Future<Diagram> _drawn(DiagramWish wish) async {
    try {
      _engine ??= await _start();
      var said = await _ask(wish.told);
      if (said['wanted'] case final List<Object?> wanted) {
        said = await _ask({
          ...wish.told,
          'formulas': {
            for (final each in wanted.cast<EngineMessage>())
              each['key']! as String: ?await formulaPicture(
                each['tex']! as String,
                (each['size']! as num).toDouble(),
              ),
          },
        });
      }
      switch (said) {
        case {'gone': 'preview-too-large'}:
          close();
          return UndrawnDiagram('The diagram is too large to show.');
        case {'gone': _}:
          close();
          return _failed;
        case {'message': final String message}:
          return UndrawnDiagram(message);
      }
      return DrawnDiagram(said);
    } on TimeoutException {
      close();
      return UndrawnDiagram('The diagram took too long to draw.');
    } on Object {
      close();
      return _failed;
    }
  }

  Future<EngineMessage> _ask(EngineMessage wish) {
    final answer = _answer = Completer();
    _engine!.call('draw', [wish]);
    return answer.future.timeout(_limit);
  }

  void _said(EngineMessage said) {
    final answer = _answer;
    if (answer != null && !answer.isCompleted) return answer.complete(said);
    if (said.containsKey('gone')) close();
  }

  Future<SealedEngine> _start() async => SealedEngine.start(
    await sealedEngineDocument(
      scripts: const ['pele', 'mermaid'],
      start: 'startDiagrams',
      options: const {},
      policy: _policy,
    ),
    onMessage: _said,
    onGone: (code) => _said({'gone': code}),
  );
}
