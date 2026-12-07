part of 'session_state.dart';

extension SessionPanels on SessionState {
  Future<void> showTurns(DiffScope scope) async {
    diff.scope.value = scope;
    await readChanges();
  }

  Future<void> readChanges() async {
    final generation = _generation;
    final diffRequest = ++diff.requests;
    bool isLatest() =>
        generation == _generation && diffRequest == diff.requests;
    final session = _session;
    try {
      final scope = diff.scope.value;
      if (scope is UncommittedChanges || scope is BranchChanges) {
        final checkout = git.value.backend;
        final files = scope is BranchChanges
            ? await checkout.branchChanges(
                hideWhitespace: diff.hideWhitespace.value,
                baseRef: diff.baseRef.value,
              )
            : await checkout.uncommittedChanges(
                hideWhitespace: diff.hideWhitespace.value,
              );
        if (!isLatest()) return;
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = null;
        diff.changed.value = files;
        return;
      }
      final read = session == null
          ? const <BridgeTurn>[]
          : await session.turns();
      if (!isLatest()) return;
      _setTurns(read);
      final pair = compared(read, scope);
      if (pair == null || session == null) {
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = (
          title: 'No finished turn yet',
          text: 'A turn’s changes appear here when it ends.',
        );
        diff.changed.value = const [];
        return;
      }
      final files = await session.turnChanges(
        pair.from.number,
        pair.to.number,
        hideWhitespace: diff.hideWhitespace.value,
      );
      if (!isLatest()) return;
      diff.shownScope.value = scope;
      diff.shown.value = pair;
      diff.changesProblem.value = null;
      diff.changed.value = files;
    } on Object catch (error) {
      if (!isLatest()) return;
      diff.changesProblem.value = (
        title: 'No changes shown',
        text: 'Could not show the changes: $error',
      );
      diff.changed.value = null;
    }
  }

  /// Compares the branch with another base, or with T3's automatic base for null, and re-reads.
  Future<void> selectBaseRef(String? ref) {
    diff.baseRef.value = ref;
    return readChanges();
  }

  Future<String> patch(String path) {
    final scope = diff.shownScope.value;
    if (scope is BranchChanges) {
      return git.value.backend.branchPatch(
        path,
        hideWhitespace: diff.hideWhitespace.value,
        baseRef: diff.baseRef.value,
      );
    }
    if (scope is UncommittedChanges) {
      return git.value.backend.uncommittedPatch(
        path,
        hideWhitespace: diff.hideWhitespace.value,
      );
    }
    final pair = diff.shown.value;
    final session = _session;
    if (pair == null || session == null) return Future.value('');
    return session.turnPatch(
      pair.from.number,
      pair.to.number,
      path,
      hideWhitespace: diff.hideWhitespace.value,
    );
  }

  Future<void> readStatistics() async {
    final session = _session;
    final generation = _generation;
    if (session == null) return;
    try {
      final read = await session.statistics();
      if (generation != _generation) return;
      statistics.value = read;
      statisticsProblem.value = null;
    } on Object catch (error) {
      if (generation != _generation) return;
      final text = 'Could not read the statistics: $error';
      statisticsProblem.value = (title: 'No statistics shown', text: text);
      notify(NoticeLevel.warning, text);
    }
    try {
      final window = await session.context();
      if (generation != _generation) return;
      contextWindow.value = window;
    } on Object catch (error) {
      if (generation != _generation) return;
      notify(NoticeLevel.warning, 'Could not read the context window: $error');
    }
    await _read(
      generation,
      'the usage limits',
      session.usageLimits,
      (value) => limits.value = value,
    );
  }
}
