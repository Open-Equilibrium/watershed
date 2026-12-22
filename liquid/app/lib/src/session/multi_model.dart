part of 'session_state.dart';

typedef _StartHost = ({String? address, String? environment});
typedef _Tried = ({String thread, _StartHost at, List<Object?> sent});

class _AlreadyStarted implements Exception {
  _AlreadyStarted(this.thread, this.at, this.root);

  final String thread;
  final _StartHost at;
  final String root;
}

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

  _StartHost get _startHost =>
      (address: startAddress, environment: environment);

  bool get takesSeveralModels =>
      draft &&
      !builtIn &&
      !newAgent &&
      !_state.agents.composing.value &&
      _state.main == null;

  Future<bool> _sendToEach(
    List<BridgeModelChoice> chosen,
    String text, {
    required List<BridgeAttachment> attachments,
    required List<BridgeReviewComment> reviewComments,
    required List<BridgePreviewAnnotation> previewAnnotations,
    required List<BridgeThreadReference> threads,
  }) async {
    final root = startRoot.value;
    final from = base.value;
    if (root == null || from == null) {
      _state.notify(
        NoticeLevel.warning,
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
          NoticeLevel.error,
          'Provider for ${modelNameOf(providers.value, model)} is unavailable.',
        );
        return false;
      }
    }
    final picked = issue.value;
    final mode = permissions.value;
    final (:choice, :changes) = tools.given;
    final prompt = picked == null ? text : _issuePrompt(picked.detail, text);
    final at = _startHost;
    final sent = [
      at,
      root,
      from,
      mode,
      choice,
      ...changes.skills,
      null,
      ...changes.servers,
      null,
      prompt,
      for (final attachment in attachments) attachment.id,
      ...reviewComments,
      ...previewAnnotations,
      ...threads,
    ];
    final shots = <BridgeAttachment>[];
    final failed = <BridgeModelChoice, Object>{};
    HostBackend? host;
    starting.value = true;
    try {
      final to = host = hostToStart(startAddress);
      final uploaded = await _state._withShots(
        attachments,
        previewAnnotations,
        to,
        shots,
      );
      Future<void> startOn(BridgeModelChoice model) async {
        try {
          final thread = await _startOnce(
            to,
            at,
            root,
            model,
            sent,
            (thread) => to.start(
              root,
              prompt,
              model,
              thread: thread,
              title: picked?.detail.summary.title,
              base: from,
              permissions: mode,
              attachments: uploaded,
              reviewComments: reviewComments,
              previewAnnotations: previewAnnotations,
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
    if (started.isNotEmpty) {
      _state.notify(
        NoticeLevel.info,
        'Started ${plural(started.length, 'thread')} in background',
      );
      unawaited(_state.loadStart());
    }
    if (failed.isEmpty) {
      issue.value = null;
      return true;
    }
    final earlier = failed.values.whereType<_AlreadyStarted>();
    _state.notify(
      earlier.length == failed.length ? NoticeLevel.info : NoticeLevel.error,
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
    if (started.isEmpty && earlier.isEmpty) {
      unawaited(_state._discardShots(host, shots));
    } else {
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
    _StartHost at,
    String root,
    BridgeModelChoice model,
    List<Object?> shown,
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
    final before = _tried[key];
    final same = before == null || listEquals(before.sent, sent);
    var thread = before?.thread ?? _newThreadId();
    if (before != null) {
      final there = before.at == at
          ? host
          : _state.liveHost(before.at.address, before.at.environment);
      final found = await _lookUp(there, thread, root);
      if (found.started case final started?) {
        started.close();
        _tried.remove(key);
        if (same) return thread;
        throw _AlreadyStarted(thread, before.at, found.root);
      }
      thread = before.at == at ? found.thread : _newThreadId();
    }
    _tried[key] = (
      thread: thread,
      at: at,
      sent: same || thread != before.thread ? sent : const [],
    );
    SessionBackend? opened;
    try {
      opened = await start(thread);
    } on Object {
      try {
        opened = (await _lookUp(host, thread, root)).started;
      } on Object catch (_) {}
      if (opened == null) rethrow;
      if (_tried[key]!.sent.isEmpty) {
        opened.close();
        _tried.remove(key);
        throw _AlreadyStarted(thread, at, root);
      }
    }
    opened.close();
    _tried.remove(key);
    return thread;
  }
}
