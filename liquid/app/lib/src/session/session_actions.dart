part of 'session_state.dart';

const _mentionsTakeNoAttachments =
    'Attachments do not go to another agent yet. Remove them to send.';
const _mentionsTakeNoReviews =
    'Diff comments do not go to another agent yet. Remove them to send.';
const _mentionsTakeNoAnnotations =
    'Browser annotations do not go to another agent yet. Remove them to send.';

extension SessionActions on SessionState {
  String? get composerAddress =>
      _session == null ? startAddress : sessionAddress;

  void annotate(
    BridgePreviewAnnotation annotation, {
    required bool send,
    Uint8List? screenshot,
  }) {
    if (annotation.screenshot != null) _shots[annotation] = screenshot;
    _setPending(_session?.id, [...annotations.value, annotation]);
    if (send) annotationSend.value++;
  }

  Future<BridgeAttachment> uploadAttachment(
    String? address,
    BridgeAttachmentKind kind,
    String name,
    String mimeType,
    Uint8List bytes,
  ) => _connected(address).uploadAttachment(kind, name, mimeType, bytes);

  Future<void> discardAttachment(String? address, String id) =>
      _connected(address).discardAttachment(id);

  Future<List<BridgeAttachment>> _withShots(
    List<BridgeAttachment> attachments,
    List<BridgePreviewAnnotation> annotations,
    String? address,
    List<BridgeAttachment> uploaded,
  ) async {
    for (final annotation in annotations) {
      if ((annotation.screenshot, _shots[annotation]) case (
        final name?,
        final bytes?,
      )) {
        uploaded.add(
          await uploadAttachment(
            address,
            BridgeAttachmentKind.image,
            name,
            'image/png',
            bytes,
          ),
        );
      }
    }
    return [...attachments, ...uploaded];
  }

  Future<bool> send(
    String text, {
    bool steer = false,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
    List<BridgeRequest> decline = const [],
    SessionBackend? origin,
  }) async {
    final session = origin ?? _session;
    var shotsAt = composerAddress;
    final shots = <BridgeAttachment>[];
    bool moved() => !identical(session, _session);
    try {
      if (session != null) {
        final mention = agents.isMention(text);
        if (mention) {
          final refusal = _agentRefusal(
            attachments,
            reviewComments,
            previewAnnotations,
          );
          if (refusal != null) {
            notify(NoticeLevel.error, refusal);
            return false;
          }
        }
        for (final request in decline) {
          if (!await respond(request, 'decline', origin: session) || moved()) {
            return false;
          }
        }
        if (moved()) return false;
        if (mention) return await agents.mention(text);
        final uploaded = await _withShots(
          attachments,
          previewAnnotations,
          shotsAt,
          shots,
        );
        if (moved()) {
          _discardShots(shotsAt, shots);
          return false;
        }
        await session.send(
          text,
          steer: steer,
          attachments: uploaded,
          reviewComments: reviewComments,
          previewAnnotations: previewAnnotations,
        );
        return true;
      }
      if (agents.composing.value) {
        final refusal = _agentRefusal(
          attachments,
          reviewComments,
          previewAnnotations,
        );
        if (refusal != null) {
          notify(NoticeLevel.error, refusal);
          return false;
        }
        return await agents.start(text);
      }
      if (startingThread.value) return false;
      final chosen = model.value;
      if (chosen == null) {
        notify(NoticeLevel.error, 'No model is available.');
        return false;
      }
      final project = startRoot.value != null;
      final mode = permissions.value;
      final fromBase = project && newWorktree.value ? base.value : null;
      final inWorktree = project && !newWorktree.value ? worktree.value : null;
      final target = await newTarget();
      shotsAt = target.address;
      final switchRequest = ++_switchRequests;
      startingThread.value = true;
      try {
        final SessionBackend next;
        final HostBackend host;
        try {
          host = _connected(target.address);
          next = await host.start(
            target.root,
            text,
            chosen,
            base: fromBase,
            worktree: inWorktree,
            permissions: mode,
            builtIn: nextBuiltIn.value,
            attachments: await _withShots(
              attachments,
              previewAnnotations,
              shotsAt,
              shots,
            ),
            reviewComments: reviewComments,
            previewAnnotations: previewAnnotations,
          );
        } on Object {
          if (!project) await discardFolder(target.root);
          rethrow;
        }
        if (switchRequest == _switchRequests) threadStarted.value = next.id;
        nextBuiltIn.value = false;
        unawaited(loadStart());
        final attached = await _attach(
          next,
          switchRequest,
          host,
          target.address,
          target.root,
          () => true,
        );
        if (attached) composerDrafts.carryFrom(startDraft);
      } finally {
        startingThread.value = false;
      }
      return true;
    } on Object catch (error) {
      _discardShots(shotsAt, shots);
      notify(NoticeLevel.error, 'Could not send the message: $error');
      return false;
    }
  }

  void _discardShots(String? address, List<BridgeAttachment> shots) {
    for (final shot in shots) {
      unawaited(discardAttachment(address, shot.id).catchError((Object _) {}));
    }
  }

  String? _agentRefusal(
    List<BridgeAttachment> attachments,
    List<BridgeReviewComment> reviewComments,
    List<BridgePreviewAnnotation> previewAnnotations,
  ) {
    if (attachments.isNotEmpty) return _mentionsTakeNoAttachments;
    if (reviewComments.isNotEmpty) return _mentionsTakeNoReviews;
    if (previewAnnotations.isNotEmpty) return _mentionsTakeNoAnnotations;
    return null;
  }

  Future<void> addProject(String root) async {
    try {
      await projects.add(root);
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not remember the project: $error');
    }
  }

  Future<void> removeProject(String root) async {
    if (startRoot.value == root) chooseStartRoot(null);
    try {
      await projects.remove(root);
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not remove the project: $error');
    }
  }

  void chooseStartRoot(String? root, {String? address}) {
    final host = _startHostAddress;
    startRoot.value = root;
    if (root != null) _projectAddress = address;
    if (_startHostAddress != host && _session == null) {
      model.value = null;
    } else if (_offeredDefault(providers.value) case final choice?) {
      model.value = choice;
    }
    base.value = null;
    worktree.value = null;
    permissions.value = defaultPermissions;
    if (_session == null) _showStartCheckout();
    unawaited(loadStart());
  }

  Future<void> discardFolder(String root) async {
    try {
      await folders?.discardIfEmpty(root);
    } on Object catch (_) {}
  }

  Future<({String? address, String root})> newTarget() async {
    final root = startRoot.value;
    if (root != null) return (address: _projectAddress, root: root);
    final folders = this.folders;
    if (folders == null) {
      throw StateError('Liquid has no folder for a thread without a project.');
    }
    return (address: null, root: await folders.create());
  }

  Future<void> setBranch(String branch, {String? worktree}) async {
    final session = _session;
    if (session == null) return;
    final generation = _generation;
    await session.setBranch(branch, worktree: worktree);
    if (generation == _generation) _setGit(session.git());
  }

  Future<void> stop() async {
    try {
      await _session?.stop();
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not stop the turn: $error');
    }
  }

  Future<void> sendQueuedNow(BridgeTurn turn) => _act(
    () => _session!.sendQueuedNow(turn.number),
    'send the queued message',
  );
  Future<void> editQueued(BridgeTurn turn, String text) => _savingQueued(
    turn,
    () => _session!.editQueued(turn.number, text),
    'update the queued message',
  );
  Future<void> _savingQueued(
    BridgeTurn turn,
    Future<void> Function() action,
    String what,
  ) async {
    savingQueued.value = {...savingQueued.value, turn.number};
    try {
      await _act(action, what);
    } finally {
      savingQueued.value = {...savingQueued.value}..remove(turn.number);
    }
  }

  Future<void> cancelQueued(BridgeTurn turn) => _act(
    () => _session!.cancelQueued(turn.number),
    'remove the queued message',
  );

  Future<bool> respond(
    BridgeRequest request,
    String decision, {
    SessionBackend? origin,
  }) =>
      _act(() => (origin ?? _session)!.respond(request.id, decision), 'answer');

  Future<void> answer(
    BridgeRequest request,
    List<BridgeQuestionAnswer> answers,
  ) => _act(() => _session!.answer(request.id, answers), 'answer');

  Future<void> dismiss(BridgeRequest request) =>
      _act(() => _session!.dismiss(request.id), 'dismiss the question');

  Future<bool> revert(int turn, {required bool restoreFiles}) async {
    final generation = _generation;
    try {
      final text = await _session!.revert(turn, restoreFiles: restoreFiles);
      if (generation == _generation) draft.value = text;
      return true;
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not revert: $error');
      return false;
    }
  }

  Future<void> fork(int turn) async {
    final session = _session;
    final address = _sessionAddress;
    final root = _sessionRoot;
    final generation = _generation;
    try {
      final id = await session!.fork(turn);
      if (generation != _generation) return;
      await openThread(id, address: address, root: root!);
      unawaited(loadStart());
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Failed to fork this response. $error');
    }
  }

  Future<void> setModel(BridgeModelChoice next) async {
    if (_session case final session?) {
      final generation = _generation;
      await _act(() async {
        await session.setModel(next);
        if (generation == _generation) model.value = next;
      }, 'apply the model selection');
      await readStatistics();
    } else {
      model.value = next;
    }
  }

  Future<void> toggleFavorite(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(favorites.value, model);
    favorites.value = next;
    final host = _viewProject;
    if (host == null) return;
    await _act(() => host.setFavorites(next), 'save the favorite models');
  }

  Future<BridgeCatalog?> providerCatalog() async {
    final root = sessionRoot;
    final instance = model.value?.instance;
    final host = _viewProject;
    if (root == null || instance == null || host == null) return null;
    return host.catalog(root, instance);
  }

  Future<void> setPermissions(BridgePermissions next) async {
    if (_session case final session?) {
      final generation = _generation;
      await _act(() async {
        await session.setPermissions(next);
        if (generation == _generation) permissions.value = next;
      }, 'change the permissions');
    } else {
      permissions.value = next;
    }
  }

  Future<bool> onlySessionInWorktree(
    String id, {
    String? address,
    required String root,
  }) => _connected(address).onlySessionInWorktree(root, id);

  Future<bool> delete(
    String id, {
    required bool worktree,
    required String root,
    String? address,
  }) async {
    try {
      if (_session?.id == id && _sessionAddress == address) {
        await newSession();
      }
      await _connected(address).delete(root, id, worktree: worktree);
      _setPending(id, const []);
      threadDeleted.value = id;
      await loadStart();
      return true;
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not delete the thread: $error');
      return false;
    }
  }

  Future<bool> changeThread({
    required String? address,
    required String root,
    required String id,
    required BridgeThreadChange change,
  }) => _act(() async {
    await _connected(address).changeThread(root, id, change);
    await loadStart();
  }, 'change the thread');

  Future<void> snoozeThread({
    required String? address,
    required String root,
    required String id,
    required DateTime until,
  }) => _act(() async {
    await _connected(address)
        .snoozeThread(root, id, untilMs: until.millisecondsSinceEpoch);
    await loadStart();
  }, 'snooze the thread');

  Future<bool> reorderThread({
    required String? address,
    required String root,
    required String id,
    required bool pinned,
    String? before,
    String? after,
  }) => _act(() async {
    await _connected(address)
        .reorderThread(root, id, pinned: pinned, before: before, after: after);
    await loadStart();
  }, pinned ? 'reorder pinned threads' : 'reorder active threads');

  Future<List<BridgeHostProject>> hostProjectsOf(String? address) async =>
      _connected(address).hostProjects();

  Future<bool> moveThread({
    required String? address,
    required String root,
    required String id,
    required String? target,
  }) async {
    try {
      await _connected(address).moveThread(root, id, target);
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not change the workspace. $error');
      return false;
    }
    notify(NoticeLevel.info, 'Thread workspace updated');
    await loadStart();
    final moved = recent.value
        .where((l) => l.thread.id == id && l.address == address)
        .firstOrNull;
    if (moved != null &&
        _session?.id == id &&
        _sessionAddress == address &&
        _sessionRoot != moved.root) {
      await openThread(id, address: address, root: moved.root);
    }
    return true;
  }

  Future<void> toggleOpenPin() => _changeOpen(
    (placement) =>
        placement.pinned ? BridgeThreadChange.unpin : BridgeThreadChange.pin,
  );

  Future<void> toggleOpenSettle() => _changeOpen(
    (placement) => placement.settled
        ? BridgeThreadChange.unsettle
        : BridgeThreadChange.settle,
  );

  Future<void> _changeOpen(
    BridgeThreadChange Function(BridgeThreadPlacement placement) choose,
  ) async {
    final id = _session?.id;
    final root = _sessionRoot;
    final listed = recent.value
        .where((l) => l.thread.id == id && l.address == _sessionAddress)
        .firstOrNull;
    if (id == null || root == null || listed == null) return;
    await changeThread(
      address: _sessionAddress,
      root: root,
      id: id,
      change: choose(listed.thread.placement),
    );
  }

  Future<void> renameSession(String title) => _act(() async {
    final id = _session?.id;
    final address = _sessionAddress;
    final root = _sessionRoot;
    if (id == null || root == null) return;
    await _connected(address).rename(root, id, title: title);
    if (_session?.id == id && _sessionAddress == address) {
      sessionTitle.value = title;
    }
    await loadStart();
  }, 'rename the thread');

  Future<void> archive(
    String id, {
    String? address,
    required String root,
    required bool archived,
  }) => _act(() async {
    await _connected(address).archive(root, id, archived: archived);
    if (archived) {
      _setPending(id, const []);
      _archived.add(id);
    }
    await loadStart();
  }, archived ? 'archive the thread' : 'restore the thread');

  Future<String?> exportRecord({
    required String host,
    required String day,
  }) async {
    try {
      return await _session?.exportRecord(host: host, day: day);
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not export the record: $error');
      return null;
    }
  }

  Future<void> stopServer(int pid, int port) =>
      _act(() => _session!.stopServer(pid, port), 'stop server');

  Future<void> setAutomationEnabled(String id, bool enabled) => _act(
    () => _session!.setAutomationEnabled(id, enabled: enabled),
    'update automation',
  );

  Future<void> runAutomation(String id) =>
      _act(() => _session!.runAutomationNow(id), 'run automation');

  Future<void> mergeBack() async {
    final target = lineage.value?.rows
        .where((row) => row.mergeTarget)
        .firstOrNull
        ?.threadId;
    final generation = _generation;
    try {
      await _session!.mergeBack();
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not merge back: $error');
      return;
    }
    final root = _sessionRoot;
    if (target != null && generation == _generation && root != null) {
      await openThread(target, address: _sessionAddress, root: root);
    }
  }

  Future<void> disconnect() =>
      _act(() => _session!.disconnect(), 'disconnect agent thread');

  Future<void> stopSubagent(String id) =>
      _act(() => _session!.stopSubagent(id), 'stop subagent');

  Future<bool> _act(Future<void> Function() action, String what) async {
    try {
      await action();
      return true;
    } on Object catch (error) {
      notify(NoticeLevel.error, 'Could not $what: $error');
      return false;
    }
  }
}
