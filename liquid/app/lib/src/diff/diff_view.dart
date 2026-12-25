import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../listening.dart';
import '../menu.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../session/diff_state.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'base_ref_picker.dart';
import 'diff_model.dart';
import 'diff_settings.dart';
import 'file_tile.dart';
import 'menu_trigger.dart';
import 'review_comments.dart';
import 'revert_dialog.dart';
import 'stacked_diff.dart';
import 'test_files.dart';
import 'turn_header.dart';
import '../session/turn_scope.dart';

String diffKeys() =>
    '${Fixed.turnMenu.display} turn · ${Fixed.previousOrNextFile.display} file · '
    '${Fixed.foldFolder.display} folder · ${Fixed.previousOrNextHunk.display} change · '
    '${Fixed.unifiedOrSplit.display} stacked/split · ${Fixed.hideWhitespace.display} whitespace';

class const DiffView({
  super.key,
  required final SessionState state,
  required final DiffSettingsController settings,
  required final ValueChanged<String> onOpenUrl,
  required final ValueChanged<String> onOpenFile,
  final PatchParser parse = parsePatchInBackground,
}) extends StatefulWidget {
  @override
  State<DiffView> createState() => _DiffViewState();
}

class _DiffViewState() extends State<DiffView> with Listening {
  late final _thread = widget.state.thread;
  List<BridgeFileChange> _changes = const [];
  BridgeFileChange? _selected;
  var _line = -1;
  final _stack = GlobalKey<StackedDiffState>();

  int _generation = 0;

  static const _textless =
      'No text changes to show, as for a binary file or a new file mode.';
  static const _cut = 'This file is too large to show in full.';
  static const _incomplete =
      'This diff exceeds the size limit. Some changes may be missing here.';
  bool _loaded = false;
  final _focus = FocusNode(debugLabel: 'diff');

  final _folded = <String>{};
  final _collapsed = <String>{};

  var _opened = false;
  final _keys = <String, GlobalKey>{};

  final _scroll = ScrollController();

  final _turnMenu = GlobalKey<MenuButtonState<DiffScope>>();

  ReviewDraft? _draft;

  DiffComments _comments(List<BridgeReviewComment> saved) {
    final section = diffSection(
      _thread.diff.shownScope.value,
      turn: _thread.diff.shown.value?.to.number,
      repository: _thread.diff.shownRepository,
    );
    return DiffComments(
      comments: saved,
      draft: _draft,
      section: section,
      onSelect: (path, index, {required extend}) => setState(() {
        final draft = _draft;
        final from =
            extend &&
                draft != null &&
                draft.section == section.id &&
                draft.path == path
            ? draft.anchor
            : index;
        _draft = (section: section.id, path: path, anchor: from, end: index);
      }),
      onCancel: () => setState(() => _draft = null),
      onSubmit: (comment) {
        _thread.diff.comments.value = [...saved, comment];
        setState(() => _draft = null);
      },
      onDelete: (comment) => _thread.diff.comments.value = [
        for (final kept in saved)
          if (!identical(kept, comment)) kept,
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    listen(_thread.diff.changed, _show);
    listen(_thread.diff.shown, _rebuild);
    listen(_thread.diff.shownScope, _rebuild);
    afterBuild(() {
      unawaited(_thread.readChanges());
      _focus.requestFocus();
      _show();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _rebuild() => setState(() => _generation++);

  void _show() {
    final changes = _thread.diff.changed.value;
    if (changes == null) return;
    setState(() {
      _changes = changes;
      _loaded = true;
      _generation++;
      if (!_opened && widget.settings.value.filesCollapsed) {
        _collapsed.addAll(changes.map((change) => change.path));
      }
      _opened = true;
      _selected =
          changes
              .where((change) => change.path == _selected?.path)
              .firstOrNull ??
          changes.firstOrNull;
    });
  }

  Future<FilePatch> _load(BridgeFileChange change) async {
    try {
      final patch = await _thread.patch(change);
      final lines = await widget.parse(patch.text);
      final path = patch.cut ? _thread.openablePath(change) : null;
      return (
        lines: lines,
        note: patch.cut
            ? _cut
            : lines.isEmpty
            ? _textless
            : null,
        open: path == null ? null : () => widget.onOpenFile(path),
      );
    } on Object catch (error) {
      return (
        lines: const <DiffLine>[],
        note: 'Could not show the changes: $error',
        open: null,
      );
    }
  }

  bool _folderFolded(String path) =>
      _folded.any((folder) => path.startsWith('$folder/'));

  bool _testHidden(String path) =>
      widget.settings.value.hideTestFiles && isTestFile(path);

  List<BridgeFileChange> get _visible => [
    for (final change in _changes)
      if (!_folderFolded(change.path) && !_testHidden(change.path)) change,
  ];

  int get _testCount => _changes.where((c) => isTestFile(c.path)).length;

  void _reveal(BridgeFileChange change) {
    setState(() {
      _selected = change;
      _line = -1;
    });
    if (_visible.contains(change)) _scrollToFile(change);
  }

  void _scrollToFile(BridgeFileChange change) =>
      scrollToRow(this, _scroll, _keys.putIfAbsent(change.path, GlobalKey.new));

  void _move(int step) {
    final files = _visible;
    if (files.isEmpty) return;
    final index = files.indexWhere((file) => file.path == _selected?.path);
    final next = (index < 0 ? (step > 0 ? -1 : files.length) : index) + step;
    if (next >= 0 && next < files.length) _reveal(files[next]);
  }

  DiffPlace? get _place => switch (_selected) {
    final file? => (file: file, line: _line),
    null => null,
  };

  Future<void> _moveChange(int by) async {
    final from = _place;
    final next = from == null
        ? null
        : await _stack.currentState?.nextChange(from, by);
    if (!mounted || next == null || _place != from) return;
    setState(() {
      _selected = next.file;
      _line = next.line;
    });
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _stack.currentState?.showPlace(by),
    );
  }

  void _toggleFile(String path) => setState(() {
    if (!_collapsed.remove(path)) _collapsed.add(path);
  });

  void _collapseAll(bool collapse) => setState(() {
    _collapsed.clear();
    if (collapse) _collapsed.addAll(_changes.map((change) => change.path));
  });

  void _toggleFolder(String folder) => setState(() {
    if (!_folded.remove(folder)) _folded.add(folder);
  });

  String get _selectedFolder {
    final path = _selected?.path;
    if (path == null || !path.contains('/')) return '';
    return path.substring(0, path.lastIndexOf('/'));
  }

  void _fold() {
    if (_selectedFolder.isNotEmpty) {
      setState(() => _folded.add(_selectedFolder));
    }
  }

  void _unfold() {
    final folder = _selectedFolder;
    setState(
      () => _folded.removeWhere(
        (folded) => folder == folded || folder.startsWith('$folded/'),
      ),
    );
  }

  void _change(DiffSettings settings) {
    final whitespace =
        settings.hideWhitespace != widget.settings.value.hideWhitespace;
    unawaited(widget.settings.change(settings));
    setState(() {
      if (whitespace) _generation++;
    });
  }

  void _showLayout(DiffLayout layout) =>
      _change(widget.settings.value.copyWith(layout: layout));

  void _switchLayout() => _showLayout(_layout == .stacked ? .split : .stacked);

  DiffLayout get _layout => widget.settings.value.layout;

  void _switchWhitespace() => _change(
    widget.settings.value.copyWith(
      hideWhitespace: !widget.settings.value.hideWhitespace,
    ),
  );

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      ...Fixed.previousOrNextFile.bind([() => _move(-1), () => _move(1)]),
      ...Fixed.foldFolder.bind([_fold, _unfold]),
      ...Fixed.previousOrNextHunk.bind([
        () => unawaited(_moveChange(-1)),
        () => unawaited(_moveChange(1)),
      ]),
      ...Fixed.unifiedOrSplit.bind([_switchLayout]),
      ...Fixed.hideWhitespace.bind([_switchWhitespace]),
      ...Fixed.turnMenu.bind([() => _turnMenu.currentState?.show()]),
    },
    child: Focus(
      focusNode: _focus,
      child: ValueListenableBuilder(
        valueListenable: _thread.git,
        builder: (context, git, _) => ListenableBuilder(
          listenable: .merge([
            git.status,
            _thread.diff.changesProblem,
            _thread.diff.baseRef,
            _thread.diff.repository,
            _thread.diff.sections,
            _thread.diff.section,
            _thread.diff.incomplete,
            _thread.diff.commitsAt,
            _thread.repositories,
          ]),
          builder: (context, _) {
            final repository =
                (git.status.value?.repository ?? false) ||
                _thread.diffRepository != null;
            final problem = _thread.diff.changesProblem.value;
            return problem == null
                ? _content(context, repository)
                : _empty(context, repository, problem.title, problem.text);
          },
        ),
      ),
    ),
  );

  BaseRefPicker _basePicker() {
    final repository = _thread.diffRepository;
    final own = repository == null ? _thread.git.value.status.value : null;
    final chosen = _thread.diff.baseRef.value;
    return BaseRefPicker(
      head: repository?.branch ?? own?.branch ?? '',
      base: chosen ?? own?.branchBase ?? 'Automatic',
      chosen: chosen,
      loadRefs: _thread.diffRefs,
      onChoose: (ref) => unawaited(_thread.selectBaseRef(ref)),
    );
  }

  static bool _ofGit(DiffScope scope) => switch (scope) {
    BranchChanges() || UncommittedChanges() || OneCommit() => true,
    LatestTurn() || OneTurn() || AllTurns() => false,
  };

  Widget? _repositoryPicker() {
    final others = _thread.diffRepositories;
    if (others.isEmpty) return null;
    final chosen = _thread.diffRepository;
    final folder = projectName(_thread.root ?? '');
    final name = chosen?.name ?? folder;
    return MenuButton<BridgeRepository?>(
      tooltip: 'Repository: $name',
      onSelected: (repository) =>
          unawaited(_thread.selectRepository(repository)),
      entries: (choose) => [
        if (_thread.folderIsRepository)
          MenuRow(
            label: folder,
            checked: chosen == null,
            onTap: () => choose(null),
          ),
        for (final repository in others)
          MenuRow(
            label: repository.name,
            checked: repository.repositoryPath == chosen?.repositoryPath,
            onTap: () => choose(repository),
          ),
      ],
      child: MenuTrigger(name),
    );
  }

  Widget? _sectionPicker() {
    final sections = _thread.diff.sections.value;
    if (sections.every((section) => section.repositoryPath == null)) {
      return null;
    }
    String nameOf(BridgeDiffSection section) => section.repositoryPath == null
        ? projectName(_thread.root ?? '')
        : section.name;
    final shown = _thread.diff.shownSection;
    final name = shown == null ? 'All repositories' : nameOf(shown);
    return MenuButton<String>(
      key: const Key('diff sections'),
      tooltip: 'Repository: $name',
      onSelected: (key) => _thread.showSection(key.isEmpty ? null : key),
      entries: (choose) => [
        MenuRow(
          label: 'All repositories',
          checked: shown == null,
          onTap: () => choose(''),
        ),
        for (final section in sections)
          MenuRow(
            label: nameOf(section),
            trailing: section.folder.isEmpty || section.folder == section.name
                ? null
                : Text(section.folder, style: smallStyle(context.ws.textFaint)),
            checked: section == shown,
            onTap: () => choose(sectionKey(section)),
          ),
      ],
      child: MenuTrigger(name),
    );
  }

  Widget? _header(bool repository) {
    final shown = _thread.diff.shown.value;
    final scope = _thread.diff.shownScope.value;
    if (shown == null && !repository) return null;
    final files = _thread.diff.changed.value;
    return TurnHeader(
      menuKey: _turnMenu,
      turns: _thread.turns.value,
      scope: scope,
      allLines:
          scope is AllTurns &&
              files != null &&
              _thread.diff.changesProblem.value == null
          ? (
              added: files.fold(0, (sum, file) => sum + file.added),
              removed: files.fold(0, (sum, file) => sum + file.removed),
            )
          : null,
      repository: repository,
      baseRef: scope is BranchChanges ? _basePicker() : null,
      repositories: _ofGit(scope) ? _repositoryPicker() : _sectionPicker(),
      commits: () => _thread.diff.commits.value,
      commitsProblem: () => _thread.diff.commitsProblem.value,
      commitUrl: switch ((scope, _thread.diff.commitsAt.value)) {
        (OneCommit(:final sha), final at?) => '$at$sha',
        _ => null,
      },
      onOpenUrl: widget.onOpenUrl,
      listenable: .merge([_thread.diff.commits, _thread.diff.commitsProblem]),
      onMenu: () {
        if (repository) unawaited(_thread.readCommits());
      },
      onSelect: (scope) => unawaited(_thread.showTurns(scope)),
      onRevert: switch ((scope, shown)) {
        (OneTurn() || LatestTurn(), final shown?) when shown.to.checkpoint =>
          () => unawaited(confirmRevert(context, _thread, shown.to.number)),
        _ => null,
      },
    );
  }

  Widget _empty(
    BuildContext context,
    bool repository,
    String title,
    String text,
  ) {
    final header = _header(repository);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (header != null)
          Padding(
            padding: const .fromLTRB(
              WsMetrics.space7,
              WsMetrics.space5,
              WsMetrics.space7,
              0,
            ),
            child: Row(
              crossAxisAlignment: .start,
              children: [
                Expanded(child: header),
                if (_ofGit(_thread.diff.shownScope.value)) _refresh(),
              ],
            ),
          ),
        Expanded(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(
                mainAxisSize: .min,
                children: [
                  Text(
                    title,
                    style: Theme.of(context).textTheme.labelMedium
                        ?.copyWith(fontWeight: WsMetrics.fwMedium),
                  ),
                  const SizedBox(height: WsMetrics.space2),
                  Text(
                    text,
                    textAlign: .center,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _refresh() => ValueListenableBuilder(
    valueListenable: _thread.diff.reading,
    builder: (context, reading, _) => LiquidIconButton(
      key: const Key('refresh diff'),
      icon: LucideIcons.refreshCw,
      tooltip: reading ? 'Refreshing diff…' : 'Refresh diff',
      spinning: reading,
      onPressed: () => unawaited(_thread.readChanges()),
    ),
  );

  Widget _toolbar(BuildContext context) {
    final settings = widget.settings.value;
    final allCollapsed =
        _changes.isNotEmpty && _collapsed.length == _changes.length;
    return Wrap(
      crossAxisAlignment: .center,
      alignment: .end,
      spacing: WsMetrics.space3,
      runSpacing: WsMetrics.space2,
      children: [
        if (_ofGit(_thread.diff.shownScope.value)) _refresh(),
        DiffToggle(
          label: allCollapsed ? 'Expand all files' : 'Collapse all files',
          on: false,
          action: true,
          onTap: () => _collapseAll(!allCollapsed),
        ),
        Segments(
          options: const [
            (DiffLayout.stacked, 'Stacked'),
            (DiffLayout.split, 'Split'),
          ],
          selected: settings.layout,
          onSelect: _showLayout,
        ),
        DiffToggle(
          label: settings.wordWrap
              ? 'Disable line wrapping'
              : 'Enable line wrapping',
          on: settings.wordWrap,
          onTap: () => _change(settings.copyWith(wordWrap: !settings.wordWrap)),
        ),
        DiffToggle(
          label: settings.hideWhitespace
              ? 'Show whitespace changes'
              : 'Hide whitespace changes',
          on: settings.hideWhitespace,
          onTap: _switchWhitespace,
        ),
        if (_testCount > 0)
          DiffToggle(
            label: settings.hideTestFiles
                ? 'Show $_testCount hidden test ${_testCount == 1 ? 'file' : 'files'}'
                : 'Hide test files',
            on: settings.hideTestFiles,
            onTap: () => _change(
              settings.copyWith(hideTestFiles: !settings.hideTestFiles),
            ),
          ),
        DiffToggle(
          label: settings.fileTree ? 'Hide file tree' : 'Show file tree',
          on: settings.fileTree,
          onTap: () => _change(settings.copyWith(fileTree: !settings.fileTree)),
        ),
      ],
    );
  }

  Widget _content(BuildContext context, bool repository) {
    if (!_loaded) {
      return const SizedBox.expand();
    }
    if (_changes.isEmpty) {
      final scope = _thread.diff.shownScope.value;
      final title = switch (scope) {
        UncommittedChanges() => 'No uncommitted changes',
        BranchChanges() => 'No changes on this branch',
        OneCommit() => 'No changes in this commit',
        AllTurns() => 'No changes in these turns',
        _ => 'No changes in this turn',
      };
      return widget.settings.value.hideWhitespace
          ? _empty(
              context,
              repository,
              '$title with whitespace hidden',
              '${Fixed.hideWhitespace.display} shows them.',
            )
          : _empty(context, repository, title, switch (scope) {
              UncommittedChanges() =>
                'The checkout is the same as its last commit.',
              BranchChanges() => 'The branch is the same as its base.',
              OneCommit() => 'The commit changes no file.',
              _ => 'The project was the same at its end as at its start.',
            });
    }
    final added = _changes.fold(0, (sum, change) => sum + change.added);
    final removed = _changes.fold(0, (sum, change) => sum + change.removed);
    final settings = widget.settings.value;
    final visible = _visible;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .fromLTRB(
            WsMetrics.space7,
            WsMetrics.space5,
            WsMetrics.space7,
            WsMetrics.space3,
          ),
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              ?_header(repository),
              const SizedBox(height: WsMetrics.space3),
              _toolbar(context),
              const SizedBox(height: WsMetrics.space3),
              Text(
                '${_changes.length} file${_changes.length == 1 ? '' : 's'} · '
                '+$added −$removed',
                style: smallStyle(context.ws.textFaint),
              ),
              if (_thread.diff.incomplete.value) ...const [
                SizedBox(height: WsMetrics.space3),
                WarningNotice(_incomplete),
              ],
            ],
          ),
        ),
        Expanded(
          child: diffWithTree(
            showTree: settings.fileTree,
            files: () => [
              for (final change in _changes)
                if (!_testHidden(change.path)) change,
            ],
            folded: _folded,
            selected: _selected?.path,
            onTap: _reveal,
            onFold: _toggleFolder,
            stack: ValueListenableBuilder(
              valueListenable: _thread.diff.comments,
              builder: (context, saved, _) => StackedDiff(
                key: _stack,
                place: _place,
                files: visible,
                generation: _generation,
                load: _load,
                settings: settings,
                collapsed: _collapsed,
                onToggle: _toggleFile,
                keys: _keys,
                controller: _scroll,
                comments: _comments(saved),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
