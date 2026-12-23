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
    diff.reading.value = _changesOwed = true;
    try {
      final scope = diff.scope.value;
      final hideWhitespace = diff.hideWhitespace.value;
      final checkout = _diffGit;
      final repository = diffRepository;
      final source = diffSource(scope, baseRef: diff.baseRef.value);
      if (source != null) {
        final listed = await checkout.diffFiles(
          source,
          hideWhitespace: hideWhitespace,
        );
        if (!isLatest()) return;
        diff.shownGit = (git: checkout, source: listed.source);
        diff.shownRepository = repository;
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = null;
        diff.sections.value = const [];
        diff.incomplete.value = listed.incomplete;
        diff.changed.value = listed.files;
        _changesOwed = false;
        return;
      }
      diff.shownRepository = null;
      final pair = compared(turns.value, scope);
      if (pair == null || session == null) {
        diff.shownScope.value = scope;
        diff.shown.value = null;
        diff.changesProblem.value = (
          title: 'No finished turn yet',
          text: 'A turn’s changes appear here when it ends.',
        );
        diff.sections.value = const [];
        diff.incomplete.value = false;
        diff.changed.value = const [];
        _changesOwed = false;
        return;
      }
      final read = await session.turnDiff(
        pair.from.number,
        pair.to.number,
        hideWhitespace: hideWhitespace,
      );
      if (!isLatest()) return;
      diff.shownScope.value = scope;
      diff.shown.value = pair;
      diff.changesProblem.value = null;
      diff.sections.value = read.sections;
      diff.incomplete.value = read.incomplete;
      diff.showSections();
      _changesOwed = false;
    } on Object catch (error) {
      if (!isLatest()) return;
      diff.changesProblem.value = (
        title: 'No changes shown',
        text: 'Could not show the changes: $error',
      );
      diff.sections.value = const [];
      diff.incomplete.value = false;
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

  Future<BridgeFilePatch> patch(BridgeFileChange file) async {
    final hideWhitespace = diff.hideWhitespace.value;
    final session = _session;
    if (diff.shown.value case final pair? when session != null) {
      return session.turnPatch(
        pair.from.number,
        pair.to.number,
        file.path,
        hideWhitespace: hideWhitespace,
      );
    }
    final (:git, :source) = diff.shownGit!;
    return git.filePatch(source, file, hideWhitespace: hideWhitespace);
  }

  String? openablePath(BridgeFileChange file) {
    if (file.status == .deleted || file.path.startsWith('../')) return null;
    final repository = diff.shownRepository;
    if (repository == null) return file.path;
    final folder = '${worktree.value ?? root}/';
    return repository.cwd.startsWith(folder)
        ? '${repository.cwd.substring(folder.length)}/${file.path}'
        : null;
  }

  void _refreshChanges() {
    if (diff.changed.watched) unawaited(readChanges());
  }

  Future<void> readUsage() {
    _statisticsRead.owe();
    if (statistics.watched) unawaited(_statisticsRead());
    return _usageRead();
  }

  Future<bool> _readUsage() async {
    final session = _session;
    if (session == null) return true;
    final read = [
      await _fill('the context window', session.context, contextWindow),
      await _fill('the usage limits', session.usageLimits, limits),
      await _fill(
        'the limits of the usage providers',
        session.sourceLimits,
        sourceLimits,
      ),
    ];
    return !read.contains(false);
  }

  Future<bool> _readStatistics() async {
    final session = _session;
    if (session == null) return true;
    try {
      final read = await session.statistics();
      if (_left) return true;
      statistics.value = read;
      statisticsProblem.value = null;
      return true;
    } on Object catch (error) {
      if (_left) return true;
      final text = 'Could not read the statistics: $error';
      statisticsProblem.value = (title: 'No statistics shown', text: text);
      _state.notify(.warning, text);
      return false;
    }
  }
}
