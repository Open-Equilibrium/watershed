import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_password.dart';
import 'file_preview.dart';
import 'file_tree.dart' show baseName;
import 'html_render.dart' show cssHex;
import 'preview_failure.dart';
import 'sealed_engine.dart';

const _smallest = 50;
const _largest = 200;
const _step = 25;
const _openLimit = Duration(seconds: 30);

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

  Future<void> begin(
    Future<String> document, {
    required Duration within,
  }) async {
    final page = await document;
    if (!mounted) return;
    this.within(within);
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

abstract class const SealedFile({
  super.key,
  required final SessionBackend session,
  required final String path,
}) extends StatefulWidget;

mixin DressedPreview<W extends SealedFile> on SealedPreview<W> {
  Map<String, Object?>? _look;
  var size = 0;
  var zoom = 100;
  bool? _incorrect;

  Future<void> open();

  void told(EngineMessage message);

  Widget opened(BuildContext context);

  Future<void> openWith({
    required List<String> scripts,
    required String start,
    required String style,
    required String policy,
    String scriptSources = '',
    String? kind,
    int? most,
  }) async {
    try {
      final file = await widget.session.readAsset(widget.path);
      size = file.bytes.length;
      if (most != null && size > most) {
        return fail(previewFailure('document-too-large'));
      }
      await begin(
        sealedEngineDocument(
          scripts: scripts,
          start: start,
          options: {
            'name': baseName(widget.path),
            'kind': ?kind,
            'look': _look,
          },
          bytes: file.bytes,
          scriptSources: scriptSources,
          policy: policy,
          style: await previewPart(style),
        ),
        within: _openLimit,
      );
    } on Object catch (error) {
      fail(error);
    }
  }

  @override
  void answered(EngineMessage message) {
    if (message['type'] != 'password') return told(message);
    arrived();
    setState(() => _incorrect = message['incorrect']! as bool);
  }

  void _unlock(String password) {
    setState(() => _incorrect = null);
    within(_openLimit);
    engine?.call('open', [password]);
  }

  @override
  Widget build(BuildContext context) {
    if (failure case final failure?) return UnpreviewedFile(failure);
    if (_incorrect case final incorrect?) {
      return FilePassword(
        key: ValueKey(incorrect),
        incorrect: incorrect,
        onUnlock: _unlock,
      );
    }
    return opened(context);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final ws = context.ws;
    final first = _look == null;
    _look = {
      'dark': Theme.of(context).brightness == .dark,
      'surface': cssHex(ws.surface),
      'card': cssHex(ws.card),
      'text': cssHex(ws.text),
      'border': cssHex(ws.borderStrong),
    };
    first ? unawaited(open()) : engine?.call('dress', [_look]);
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
