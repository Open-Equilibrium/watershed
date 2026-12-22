import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';

import '../links/thread_link.dart';
import '../session/session_state.dart';

const linkPatience = Duration(seconds: 3);

class ThreadLinkOpener {
  ThreadLinkOpener(
    this._state, {
    required this.expected,
    required this.onOpen,
  }) {
    askedLink.addListener(_take);
    _state.hostProblems.addListener(_look);
    _state.recent.addListener(_look);
    _take();
  }

  final SessionState _state;
  final Iterable<String?> Function() expected;
  final void Function(HostThread listed) onOpen;

  ThreadLink? _waiting;
  var _asks = 0;
  Notice? _said;
  Timer? _patience;
  bool Function()? _moved;
  VoidCallback? _acted;

  void dispose() {
    _asks++;
    _waiting = null;
    _unwatch();
    askedLink.removeListener(_take);
    _state.hostProblems.removeListener(_look);
    _state.recent.removeListener(_look);
  }

  void _take() {
    final asked = askedLink.value;
    if (asked == null) return;
    askedLink.value = null;
    _asks++;
    _settle();
    final link = _waiting = parseThreadLink(asked);
    if (link == null) return _refuse('Liquid cannot open this link.');
    _watch();
    _look();
    if (_waiting != null) {
      _said = _state.notify(
        NoticeLevel.info,
        'Waiting for the agent host this link names.',
      );
    }
  }

  void _watch() {
    final (thread, drafts) = (_state.open.value.thread, _state.composerDrafts);
    final (draft, text) = (drafts.key, drafts.composer.text);
    var acted = false;
    _moved = () =>
        acted ||
        _state.open.value.thread != thread ||
        drafts.key == draft && drafts.composer.text != text;
    _acted = () => acted = true;
    HardwareKeyboard.instance.addHandler(_key);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pointer);
    _patience = Timer(linkPatience, _acted!);
  }

  void _unwatch() {
    if (_moved == null) return;
    _moved = _acted = null;
    _patience?.cancel();
    HardwareKeyboard.instance.removeHandler(_key);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pointer);
  }

  bool _key(KeyEvent event) {
    if (event is! KeyUpEvent) _acted?.call();
    return false;
  }

  void _pointer(PointerEvent event) {
    if (event is PointerDownEvent) _acted?.call();
  }

  void _settle() {
    _unwatch();
    if (_said case final said?) _state.withdraw(said);
    _said = null;
  }

  void _look() {
    final link = _waiting;
    if (link == null) return;
    if (_state.hostIn(link.environment) != null) {
      _waiting = null;
      unawaited(_answer(link, _asks));
    } else if (expected().every(_settled)) {
      _waiting = null;
      _settle();
      _refuse(_unconnected);
    }
  }

  static const _unconnected =
      'Liquid is not connected to the agent host this link names.';

  bool _settled(String? address) =>
      _state.answers(address) || _state.hostProblems.value.containsKey(address);

  Future<void> _answer(ThreadLink link, int ask) async {
    final listed = await _state.findThread(link.environment, link.thread);
    if (ask != _asks) return;
    final moved = _moved?.call() ?? true;
    _settle();
    if (listed == null) return _missing(link);
    if (!moved) return _show(link, listed);
    late final Notice offer;
    offer = _state.notify(
      NoticeLevel.info,
      'Your link to “${listed.thread.title}” can open now.',
      open: () {
        _state.withdraw(offer);
        unawaited(_openOffered(link));
      },
    );
  }

  Future<void> _openOffered(ThreadLink link) async {
    final listed = await _state.findThread(link.environment, link.thread);
    listed == null ? _missing(link) : _show(link, listed);
  }

  void _missing(ThreadLink link) => _refuse(
    _state.hostIn(link.environment) == null
        ? _unconnected
        : 'The thread this link names is not on its agent host.',
  );

  void _show(ThreadLink link, HostThread listed) {
    _state.messageAsked.value = switch (link.message) {
      final message? => (thread: _state.keyOf(listed), message: message),
      null => null,
    };
    onOpen(listed);
  }

  void _refuse(String text) => _state.notify(NoticeLevel.warning, text);
}
