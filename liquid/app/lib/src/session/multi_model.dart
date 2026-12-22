part of 'session_state.dart';

typedef _Tried = ({String thread, List<Object?> sent});

extension MultiModelSend on ThreadSession {
  void chooseModels(List<BridgeModelChoice>? next) {
    models.value = next;
    if (next == null || next.first == model.value) return;
    model.value = next.first;
    fallback.value = null;
    _modelPicked = true;
  }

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
    final sent = [
      prompt,
      for (final attachment in attachments) attachment.id,
      ...reviewComments,
      ...previewAnnotations,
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
    final started = chosen.length - failed.length;
    if (started > 0) {
      _state.notify(
        NoticeLevel.info,
        'Started ${plural(started, 'thread')} in background',
      );
      unawaited(_state.loadStart());
    }
    if (failed.isEmpty) {
      issue.value = null;
      return true;
    }
    _state.notify(
      NoticeLevel.error,
      [
        for (final MapEntry(key: model, value: error) in failed.entries)
          'Could not start ${modelNameOf(providers.value, model)}: $error',
      ].join('\n'),
    );
    unawaited(_state._discardShots(host, shots));
    if (identical(models.value, chosen)) {
      chooseModels([...chosen.where(failed.containsKey)]);
    }
    return false;
  }

  Future<String> _startOnce(
    HostBackend host,
    BridgeModelChoice model,
    List<Object?> sent,
    Future<SessionBackend> Function(String thread) start,
  ) async {
    final key = (model.instance, model.model);
    if (_tried[key] case final tried?) {
      final found = await _lookUp(host, tried.thread);
      if (found != null) _tried.remove(key);
      if (found?.started case final started?) {
        started.close();
        if (listEquals(tried.sent, sent)) return tried.thread;
      }
    }
    final thread = _tried[key]?.thread ?? _newThreadId();
    _tried[key] = (thread: thread, sent: sent);
    SessionBackend? opened;
    try {
      opened = await start(thread);
    } on Object {
      try {
        opened = (await _lookUp(host, thread))?.started;
      } on Object catch (_) {}
      if (opened == null) rethrow;
    }
    opened.close();
    _tried.remove(key);
    return thread;
  }
}
