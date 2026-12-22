import 'dart:async';

import '../links/thread_link.dart';
import '../session/session_state.dart';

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
  ThreadLink? _latest;

  void dispose() {
    _latest = null;
    askedLink.removeListener(_take);
    _state.hostProblems.removeListener(_look);
    _state.recent.removeListener(_look);
  }

  void _take() {
    final asked = askedLink.value;
    if (asked == null) return;
    askedLink.value = null;
    final link = _latest = _waiting = parseThreadLink(asked);
    if (link == null) return _refuse('Liquid cannot open this link.');
    _look();
  }

  void _look() {
    final link = _waiting;
    if (link == null) return;
    if (_state.hostIn(link.environment) != null) {
      _waiting = null;
      unawaited(_open(link));
    } else if (expected().every(_settled)) {
      _waiting = null;
      _refuse(_unconnected);
    }
  }

  static const _unconnected =
      'Liquid is not connected to the agent host this link names.';

  bool _settled(String? address) =>
      _state.answers(address) || _state.hostProblems.value.containsKey(address);

  Future<void> _open(ThreadLink link) async {
    final listed = await _state.findThread(link.environment, link.thread);
    if (_latest != link) return;
    if (listed == null) {
      return _refuse(
        _state.hostIn(link.environment) == null
            ? _unconnected
            : 'The thread this link names is not on its agent host.',
      );
    }
    _state.messageAsked.value = switch (link.message) {
      final message? => (thread: _state.keyOf(listed), message: message),
      null => null,
    };
    onOpen(listed);
  }

  void _refuse(String text) => _state.notify(NoticeLevel.warning, text);
}
