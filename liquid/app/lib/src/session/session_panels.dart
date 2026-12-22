part of 'session_state.dart';

extension ThreadPanels on ThreadSession {
  Future<void> showTurns(DiffScope scope) async {
    if (scope != diff.scope.value) diff.section.value = null;
    diff.scope.value = scope;
    await readChanges();
  }

  void showSection(String? key) {
    diff.section.value = key;
    diff.showSections();
  }

  bool get diffAvailable =>
      git.value.gitThread ||
      turns.value.any((turn) => turn.repositoriesChanged);

  bool get folderIsRepository => git.value.status.value?.repository ?? true;

  List<BridgeRepository> get diffRepositories => [
    for (final repository in repositories.value)
      if (repository.isRepository) repository,
  ];

  BridgeRepository? get diffRepository =>
      diff.repository.value ??
      (folderIsRepository ? null : diffRepositories.firstOrNull);

  Future<void> readChanges() async {
    final diffRequest = ++diff.requests;
    bool isLatest() => !_left && diffRequest == diff.requests;
    final session = _session;
    if (session == null && !draft) return;
    diff.reading.value = true;
    try {
      final scope = diff.scope.value;
      final hideWhitespace = diff.hideWhitespace.value;
      final checkout = _diffGit;
      final repository = diffRepository;
      final ofGit = switch (scope) {
        BranchChanges() => await checkout.branchChanges(
          hideWhitespace: hideWhitespace,
          baseRef: diff.baseRef.value,
        ),
        UncommittedChanges() => await checkout.uncommittedChanges(
          hideWhitespace: hideWhitespace,
        ),
        OneCommit(:final sha) => await checkout.commitFiles(
          sha,
          hideWhitespace: hideWhitespace,
        ),
        LatestTurn() || OneTurn() || AllTurns() => null,
      };
      if (ofGit != null) {
        if (!isLatest()) return;
        diff.shownGit = checkout;
        diff.shownRepository = repository;
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = null;
        diff.sections.value = const [];
        diff.changed.value = ofGit;
        return;
      }
      final read = session == null
          ? const <BridgeTurn>[]
          : await session.turns();
      if (!isLatest()) return;
      diff.shownRepository = null;
      _setTurns(read);
      final pair = compared(read, scope);
      if (pair == null || session == null) {
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = (
          title: 'No finished turn yet',
          text: 'A turn’s changes appear here when it ends.',
        );
        diff.sections.value = const [];
        diff.changed.value = const [];
        return;
      }
      final sections = await session.turnChanges(
        pair.from.number,
        pair.to.number,
        hideWhitespace: diff.hideWhitespace.value,
      );
      if (!isLatest()) return;
      diff.shownScope.value = scope;
      diff.shown.value = pair;
      diff.changesProblem.value = null;
      diff.sections.value = sections;
      diff.showSections();
    } on Object catch (error) {
      if (!isLatest()) return;
      diff.changesProblem.value = (
        title: 'No changes shown',
        text: 'Could not show the changes: $error',
      );
      diff.sections.value = const [];
      diff.changed.value = null;
    } finally {
      if (isLatest()) diff.reading.value = false;
    }
  }

  GitBackend get _diffGit {
    final repository = diffRepository;
    final session = _session;
    if (repository == null || session == null) return git.value.backend;
    return session.repositoryGit(repository.repositoryPath);
  }

  Future<void> selectRepository(BridgeRepository? repository) {
    if (repository?.repositoryPath == diffRepository?.repositoryPath) {
      return Future.value();
    }
    diff.repository.value = repository;
    diff.baseRef.value = null;
    diff.commits.value = null;
    if (diff.scope.value is OneCommit) diff.scope.value = const BranchChanges();
    return readChanges();
  }

  Future<List<BridgeRef>> diffRefs(String query) async =>
      (await _diffGit.refs(query)).refs;

  Future<BridgeSourceRepository?> _projectRemote() async {
    final projects = await host?.gitProjects() ?? const <BridgeHostProject>[];
    final own = projects.where((project) => project.root == root).firstOrNull;
    return githubRemoteOf(own?.remoteUrl);
  }

  Future<void> readCommits() async {
    final repository = diffRepository;
    final base = diff.baseRef.value;
    bool isLatest() =>
        !_left && repository == diffRepository && base == diff.baseRef.value;
    diff.commitsProblem.value = null;
    try {
      final read = await _diffGit.branchCommits(base);
      final remote = repository == null ? await _projectRemote() : null;
      if (!isLatest()) return;
      diff.commits.value = read;
      diff.commitsAt.value = remote == null
          ? null
          : 'https://github.com/${remote.owner}/${remote.name}/commit/';
    } on Object catch (error) {
      if (isLatest()) diff.commitsProblem.value = 'Could not load: $error';
    }
  }

  Future<void> selectBaseRef(String? ref) {
    diff.baseRef.value = ref;
    diff.commits.value = null;
    return readChanges();
  }

  Future<String> patch(String path) {
    final scope = diff.shownScope.value;
    final hideWhitespace = diff.hideWhitespace.value;
    final checkout = diff.shownGit ?? git.value.backend;
    switch (scope) {
      case BranchChanges():
        return checkout.branchPatch(
          path,
          hideWhitespace: hideWhitespace,
          baseRef: diff.baseRef.value,
        );
      case UncommittedChanges():
        return checkout.uncommittedPatch(path, hideWhitespace: hideWhitespace);
      case OneCommit(:final sha):
        return checkout.commitPatch(sha, path, hideWhitespace: hideWhitespace);
      case LatestTurn() || OneTurn() || AllTurns():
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
    if (session == null) return;
    try {
      final read = await session.statistics();
      if (_left) return;
      statistics.value = read;
      statisticsProblem.value = null;
    } on Object catch (error) {
      if (_left) return;
      final text = 'Could not read the statistics: $error';
      statisticsProblem.value = (title: 'No statistics shown', text: text);
      _state.notify(NoticeLevel.warning, text);
    }
    await _fill('the context window', session.context, contextWindow);
    await _fill('the usage limits', session.usageLimits, limits);
    await _fill(
      'the limits of the usage providers',
      session.sourceLimits,
      sourceLimits,
    );
  }
}
