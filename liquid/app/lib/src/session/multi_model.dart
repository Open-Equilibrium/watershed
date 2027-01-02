part of 'session_state.dart';

class _AlreadyStarted(
  final String thread,
  final StartHost at,
  final String root,
) implements Exception;

extension MultiModelSend on ThreadSession {
  void chooseModels(List<BridgeModelChoice>? next) {
    models.value = next;
    if (next == null) return;
    model.value = next.first;
    fallback.value = null;
    _modelPicked = true;
  }

  static (String, String) _nameOf(BridgeModelChoice model) =>
      (model.instance, model.model);

  StartHost get _startHost => (address: startAddress, environment: environment);

  void _reserve(OutgoingMessage message) {
    for (final model in models.value ?? const <BridgeModelChoice>[]) {
      message.targets.putIfAbsent(
        _nameOf(model),
        () => (thread: newThreadId(), at: _startHost, sent: null),
      );
    }
  }

  bool get takesSeveralModels =>
      draft &&
      !builtIn &&
      !newAgent &&
      !_state.agents.composing.value &&
      _state.main == null;

  Future<bool> _sendToEach(
    List<BridgeModelChoice> chosen,
    OutgoingMessage message,
  ) async {
    final OutgoingMessage(
      prompt: text,
      :attachments,
      :reviewComments,
      :threads,
    ) = message;
    final root = startRoot.value;
    final from = base.value;
    if (root == null || from == null) {
      _state.notify(
        .warning,
        'Choose models and a base branch. Multiple models need a new thread '
        'in a Git project. Each gets its own worktree.',
      );
      return false;
    }
    for (final model in chosen) {
      if (!providers.value.any(
        (provider) => provider.instance == model.instance && provider.available,
      )) {
        _state.notify(
          .error,
          'Provider for ${modelNameOf(providers.value, model)} is unavailable.',
        );
        return false;
      }
    }
    _reserve(message);
    final picked = issue.value;
    final (:choice, :changes) = tools.given;
    final prompt = picked == null ? text : _issuePrompt(picked.detail, text);
    final at = _startHost;
    final sent = [
      at,
      root,
      from,
      choice,
      ...changes.skills,
      null,
      ...changes.servers,
      null,
      prompt,
      for (final attachment in attachments) attachment.id,
      ...reviewComments,
      ...threads,
    ];
    final failed = <BridgeModelChoice, Object>{};
    starting.value = true;
    try {
      if (_projectChoice == .saved) await _state.newTarget(this);
      final to = hostToStart(startAddress);
      Future<void> startOn(BridgeModelChoice model) async {
        try {
          final thread = await _startOnce(
            to,
            at,
            root,
            model,
            sent,
            message,
            (id) => to.start(
              root,
              prompt,
              model,
              thread: id,
              title: picked?.detail.summary.title,
              base: from,
              permissions: .fullAccess,
              attachments: attachments,
              reviewComments: reviewComments,
              threads: threads,
              choice: choice,
              changes: changes,
            ),
          );
          if (picked == null) return;
          unawaited(
            _linkIssue(to, root, picked.detail.summary, thread: thread),
          );
        } on Object catch (error) {
          failed[model] = error;
        }
      }

      await Future.wait(chosen.map(startOn));
    } on Object catch (error) {
      failed.addAll({for (final model in chosen) model: error});
    } finally {
      starting.value = false;
    }
    final started = [
      for (final model in chosen)
        if (!failed.containsKey(model)) _nameOf(model),
    ];
    for (final key in started) {
      message.targets.remove(key);
    }
    if (started.isNotEmpty) {
      _state.notify(
        .info,
        'Started ${plural(started.length, 'thread')} in background',
      );
      unawaited(_state.loadThreadsOf(at.address));
    }
    if (failed.isEmpty) {
      issue.value = null;
      return true;
    }
    final earlier = failed.values.whereType<_AlreadyStarted>();
    _state.notify(
      earlier.length == failed.length ? .info : .error,
      [
        for (final MapEntry(key: model, value: error) in failed.entries)
          if (modelNameOf(providers.value, model) case final name)
            error is _AlreadyStarted
                ? 'The thread for $name was already started. '
                      'Check it before you send again.'
                : 'Could not start $name: $error',
      ].join('\n'),
      open: switch (earlier.firstOrNull) {
        null => null,
        final first => () => _openEarlier(first),
      },
      openLabel: 'Open thread',
    );
    if (started.isNotEmpty || earlier.isNotEmpty) {
      _state._startedWith.addAll(attachments.map((file) => file.id));
    }
    final now = models.value ?? [?model.value];
    final left = [
      for (final model in now)
        if (!started.contains(_nameOf(model))) model,
    ];
    if (left.length < now.length) {
      chooseModels(left.isEmpty ? [...failed.keys] : left);
    }
    return false;
  }

  void _openEarlier(_AlreadyStarted earlier) {
    _state.revealThread?.call();
    unawaited(
      _state.openThread(
        earlier.thread,
        address: earlier.at.address,
        root: earlier.root,
      ),
    );
  }

  Future<String> _startOnce(
    HostBackend host,
    StartHost at,
    String root,
    BridgeModelChoice model,
    List<Object?> shown,
    OutgoingMessage message,
    Future<SessionBackend> Function(String thread) start,
  ) async {
    final key = _nameOf(model);
    final sent = [
      ...model.optionIds,
      null,
      ...model.values,
      null,
      ...model.toggleIds,
      null,
      ...shown,
    ];
    final before = message.targets[key]!;
    final previous = before.sent;
    final same = previous == null || listEquals(previous, sent);
    var thread = before.thread;
    if (previous != null) {
      final there = before.at == at
          ? host
          : _state.liveHost(before.at.address, before.at.environment);
      final found = await _lookUp(there, thread, root);
      if (found.started case final started?) {
        started.close();
        if (same) return thread;
        if (!message.retrying || previous.isNotEmpty) {
          message.targets.remove(key);
        }
        throw _AlreadyStarted(thread, before.at, found.root);
      }
      thread = before.at == at ? found.thread : newThreadId();
    }
    message.targets[key] = (
      thread: thread,
      at: at,
      sent: same || thread != before.thread ? sent : const [],
    );
    await beforeDispatch(message, requireTargets: true);
    SessionBackend? opened;
    try {
      opened = await start(thread);
    } on Object {
      try {
        opened = (await _lookUp(host, thread, root)).started;
      } on Object catch (_) {}
      if (opened == null) rethrow;
      if (message.targets[key]!.sent!.isEmpty) {
        opened.close();
        message.targets.remove(key);
        throw _AlreadyStarted(thread, at, root);
      }
    }
    opened.close();
    return thread;
  }
}
