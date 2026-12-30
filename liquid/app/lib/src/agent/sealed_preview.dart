import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_password.dart';
import 'html_render.dart' show cssHex;
import 'preview_failure.dart';
import 'sealed_engine.dart';

const _openLimit = Duration(seconds: 30);
const _smallest = 50;
const _largest = 200;
const _step = 25;

mixin SealedPreview<W extends StatefulWidget> on State<W> {
  SealedEngine? engine;
  Object? failure;
  Timer? _limit;

  void answered(EngineMessage message);

  @override
  void dispose() {
    stop();
    super.dispose();
  }

  void stop() {
    arrived();
    engine?.close();
    engine = null;
  }

  void fail(Object reason) {
    if (!mounted) return;
    stop();
    setState(() => failure = reason);
  }

  void within(Duration limit) {
    arrived();
    _limit = Timer(limit, () => fail(previewFailure('preview-too-slow')));
  }

  void arrived() => _limit?.cancel();

  Future<void> begin(Future<String> document) async {
    if (!SealedEngine.draws) {
      document.ignore();
      return Future.microtask(() => fail(notOnLinux));
    }
    final page = await document;
    if (!mounted) return;
    within(_openLimit);
    final started = SealedEngine.start(
      page,
      onMessage: (message) {
        if (mounted) answered(message);
      },
      onGone: (code) => fail(previewFailure(code)),
    );
    setState(() => engine = started);
  }
}

mixin DressedPreview<W extends StatefulWidget> on SealedPreview<W> {
  Map<String, Object?>? look;
  var zoom = 100;
  bool? _incorrect;

  Future<void> open();

  void locked(EngineMessage message) {
    arrived();
    setState(() => _incorrect = message['incorrect']! as bool);
  }

  void _unlock(String password) {
    setState(() => _incorrect = null);
    within(_openLimit);
    engine?.call('open', [password]);
  }

  Widget? password({bool resetOnError = true}) => switch (_incorrect) {
    final incorrect? => FilePassword(
      key: resetOnError ? ValueKey(incorrect) : null,
      incorrect: incorrect,
      onUnlock: _unlock,
    ),
    _ => null,
  };

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final ws = context.ws;
    final first = look == null;
    look = {
      'dark': Theme.of(context).brightness == .dark,
      'surface': cssHex(ws.surface),
      'card': cssHex(ws.card),
      'text': cssHex(ws.text),
      'border': cssHex(ws.borderStrong),
    };
    if (first) {
      unawaited(open().catchError(fail));
    } else {
      engine?.call('dress', [look]);
    }
  }

  void _resize(int next) {
    setState(() => zoom = next);
    engine?.call('zoom', [next / 100]);
  }

  Widget readingBar(String details) {
    final muted = smallStyle(context.ws.textMuted);
    return Row(
      spacing: WsMetrics.space1,
      children: [
        Expanded(child: Text(details, style: muted)),
        LiquidIconButton(
          icon: LucideIcons.minus,
          tooltip: 'Decrease reading size',
          disabledReason: 'This is the smallest size',
          onPressed: zoom <= _smallest ? null : () => _resize(zoom - _step),
        ),
        SizedBox(
          width: 40,
          child: Text('$zoom%', textAlign: .center, style: muted),
        ),
        LiquidIconButton(
          icon: LucideIcons.plus,
          tooltip: 'Increase reading size',
          disabledReason: 'This is the largest size',
          onPressed: zoom >= _largest ? null : () => _resize(zoom + _step),
        ),
        LiquidIconButton(
          icon: LucideIcons.rotateCcw,
          tooltip: 'Reset reading size',
          disabledReason: 'This is the usual size',
          onPressed: zoom == 100 ? null : () => _resize(100),
        ),
      ],
    );
  }
}
