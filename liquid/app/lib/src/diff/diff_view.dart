import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'base_ref_picker.dart';
import 'diff_model.dart';
import 'diff_settings.dart';
import 'file_tile.dart';
import 'review_comments.dart';
import 'revert_dialog.dart';
import 'stacked_diff.dart';
import 'test_files.dart';
import 'turn_header.dart';
import 'turn_scope.dart';

String diffKeys() =>
    '${Fixed.turnMenu.display} turn · ${Fixed.previousOrNextFile.display} file · '
    '${Fixed.foldFolder.display} folder · ${Fixed.previousOrNextHunk.display} change · '
    '${Fixed.unifiedOrSplit.display} stacked/split · ${Fixed.hideWhitespace.display} whitespace';

class DiffView extends StatefulWidget {
  const DiffView({
    super.key,
    required this.state,
    required this.settings,
    this.parse = parsePatchInBackground,
  });

  final SessionState state;

  final DiffSettingsController settings;

  final PatchParser parse;

  @override
  State<DiffView> createState() => _DiffViewState();
}

class _DiffViewState extends State<DiffView> {
  List<BridgeFileChange> _changes = const [];
  BridgeFileChange? _selected;

  /// Bumped when the patches must load again: a new read of the changes, a new scope or whitespace.
  int _generation = 0;

  static const _textless =
      'No text changes to show, as for a binary file or a new file mode.';
  bool _loaded = false;
  final _focus = FocusNode(debugLabel: 'diff');

  final _folded = <String>{};
  final _collapsed = <String>{};

  /// Whether the first changes have been shown; the default file state applies only then.
  var _opened = false;
  final _keys = <String, GlobalKey>{};

  final _scroll = ScrollController();

  final _turnMenu = GlobalKey<MenuButtonState<DiffScope>>();

  /// The comment being written; one at a time, as T3 Code's diff has one draft.
  ReviewDraft? _draft;

  DiffComments _comments(List<BridgeReviewComment> saved) {
    final shown = widget.state.diff.shownScope.value;
    final turn = widget.state.diff.shown.value?.to.number;
    final (sectionId, title) = switch (shown) {
      OneTurn() ||
      LatestTurn() when turn != null => ('turn:$turn', 'Turn $turn'),
      AllTurns() => ('all-turns', 'All turns'),
      UncommittedChanges() => ('uncommitted', 'Uncommitted changes'),
      BranchChanges() => ('branch', 'Branch changes'),
      _ => ('diff', 'Diff'),
    };
    return DiffComments(
      comments: saved,
      draft: _draft,
      sectionId: sectionId,
      sectionTitle: title,
      onSelect: (path, index, {required extend}) => setState(() {
        final draft = _draft;
        _draft = extend && draft != null && draft.path == path
            ? (path: path, anchor: draft.anchor, end: index)
            : (path: path, anchor: index, end: index);
      }),
      onCancel: () => setState(() => _draft = null),
      onSubmit: (comment) {
        widget.state.diff.comments.value = [...saved, comment];
        setState(() => _draft = null);
      },
      onDelete: (comment) => widget.state.diff.comments.value = [
        for (final kept in saved)
          if (!identical(kept, comment)) kept,
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    widget.state.diff.changed.addListener(_show);
    widget.state.diff.shown.addListener(_rebuild);
    widget.state.diff.shownScope.addListener(_rebuild);
    unawaited(widget.state.readChanges());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _focus.requestFocus();
      _show();
    });
  }

  @override
  void dispose() {
    widget.state.diff.changed.removeListener(_show);
    widget.state.diff.shown.removeListener(_rebuild);
    widget.state.diff.shownScope.removeListener(_rebuild);
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _rebuild() => setState(() => _generation++);

  void _show() {
    final changes = widget.state.diff.changed.value;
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
      final lines = await widget.parse(await widget.state.patch(change.path));
      return (lines: lines, note: lines.isEmpty ? _textless : null);
    } on Object catch (error) {
      return (
        lines: const <DiffLine>[],
        note: 'Could not show the changes: $error',
      );
    }
  }

  bool _folderFolded(String path) =>
      _folded.any((folder) => path.startsWith('$folder/'));

  bool _testHidden(String path) =>
      widget.settings.value.hideTestFiles && isTestFile(path);

  /// The changes the stack shows: not in a folded folder, and not a hidden test file.
  List<BridgeFileChange> get _visible => [
    for (final change in _changes)
      if (!_folderFolded(change.path) && !_testHidden(change.path)) change,
  ];

  int get _testCount => _changes.where((c) => isTestFile(c.path)).length;

  void _reveal(BridgeFileChange change) {
    setState(() => _selected = change);
    final context = _keys[change.path]?.currentContext;
    if (context != null) {
      unawaited(
        Scrollable.ensureVisible(
          context,
          duration: const Duration(milliseconds: 150),
        ),
      );
      return;
    }
    final index = _visible.indexOf(change);
    if (index >= 0 && _scroll.hasClients) {
      _scroll.jumpTo(math.min(index * 36.0, _scroll.position.maxScrollExtent));
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final later = _keys[change.path]?.currentContext;
      if (later != null) unawaited(Scrollable.ensureVisible(later));
    });
  }

  void _move(int step) {
    final files = _visible;
    if (files.isEmpty) return;
    final index = files.indexWhere((file) => file.path == _selected?.path);
    final next = (index < 0 ? (step > 0 ? -1 : files.length) : index) + step;
    if (next >= 0 && next < files.length) _reveal(files[next]);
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

  void _switchLayout() => _showLayout(
    _layout == DiffLayout.stacked ? DiffLayout.split : DiffLayout.stacked,
  );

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
      ...Fixed.previousOrNextHunk.bind([() => _move(-1), () => _move(1)]),
      ...Fixed.unifiedOrSplit.bind([_switchLayout]),
      ...Fixed.hideWhitespace.bind([_switchWhitespace]),
      ...Fixed.turnMenu.bind([() => _turnMenu.currentState?.show()]),
    },
    child: Focus(
      focusNode: _focus,
      child: ValueListenableBuilder(
        valueListenable: widget.state.git,
        builder: (context, git, _) => ListenableBuilder(
          listenable: Listenable.merge([
            git.status,
            widget.state.diff.changesProblem,
            widget.state.diff.baseRef,
          ]),
          builder: (context, _) {
            final repository = git.status.value?.repository ?? false;
            final problem = widget.state.diff.changesProblem.value;
            return problem == null
                ? _content(context, repository)
                : _empty(context, repository, problem.title, problem.text);
          },
        ),
      ),
    ),
  );

  BaseRefPicker _basePicker() {
    final state = widget.state;
    final chosen = state.diff.baseRef.value;
    return BaseRefPicker(
      head: state.git.value.status.value?.branch ?? '',
      base: chosen ?? state.git.value.status.value?.branchBase ?? 'Automatic',
      chosen: chosen,
      loadRefs: () async => [
        for (final ref in (await state.git.value.backend.refs('')).refs)
          ref.shown,
      ],
      onChoose: (ref) => unawaited(state.selectBaseRef(ref)),
    );
  }

  Widget? _header(bool repository) {
    final shown = widget.state.diff.shown.value;
    final scope = widget.state.diff.shownScope.value;
    if (shown == null && !repository) return null;
    final files = widget.state.diff.changed.value;
    return TurnHeader(
      menuKey: _turnMenu,
      turns: widget.state.turns.value,
      scope: scope,
      allLines:
          scope is AllTurns &&
              files != null &&
              widget.state.diff.changesProblem.value == null
          ? (
              added: files.fold(0, (sum, file) => sum + file.added),
              removed: files.fold(0, (sum, file) => sum + file.removed),
            )
          : null,
      repository: repository,
      baseRef: scope is BranchChanges ? _basePicker() : null,
      onSelect: (scope) => unawaited(widget.state.showTurns(scope)),
      onRevert: switch ((scope, shown)) {
        (OneTurn() || LatestTurn(), final shown?) => () => unawaited(
          confirmRevert(context, widget.state, shown.to.number),
        ),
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
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (header != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space7,
              WsMetrics.space5,
              WsMetrics.space7,
              0,
            ),
            child: header,
          ),
        Expanded(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    title,
                    style: Theme.of(context).textTheme.labelMedium
                        ?.copyWith(fontWeight: WsMetrics.fwMedium),
                  ),
                  const SizedBox(height: WsMetrics.space2),
                  Text(
                    text,
                    textAlign: TextAlign.center,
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

  Widget _toolbar(BuildContext context) {
    final settings = widget.settings.value;
    final allCollapsed =
        _changes.isNotEmpty && _collapsed.length == _changes.length;
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      alignment: WrapAlignment.end,
      spacing: WsMetrics.space3,
      runSpacing: WsMetrics.space2,
      children: [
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

  Widget _tree(BuildContext context) {
    final rows = fileTree([
      for (final change in _changes)
        if (!_testHidden(change.path)) change,
    ]);
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: context.ws.border)),
      ),
      child: ListView(
        padding: const EdgeInsets.all(WsMetrics.space3),
        children: [
          for (final row in rows)
            if (!_hiddenInTree(row))
              FileTile(
                row: row,
                selected: row.change?.path == _selected?.path,
                folded: _folded.contains(row.folder),
                onTap: _reveal,
                onFold: _toggleFolder,
              ),
        ],
      ),
    );
  }

  bool _hiddenInTree(FileRow row) => _folded.any(
    (folder) =>
        row.folder.startsWith('$folder/') ||
        (row.change != null && row.folder == folder),
  );

  Widget _content(BuildContext context, bool repository) {
    if (!_loaded) {
      return const SizedBox.expand();
    }
    if (_changes.isEmpty) {
      final scope = widget.state.diff.shownScope.value;
      final title = switch (scope) {
        UncommittedChanges() => 'No uncommitted changes',
        BranchChanges() => 'No changes on this branch',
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
              _ => 'The project was the same at its end as at its start.',
            });
    }
    final added = _changes.fold(0, (sum, change) => sum + change.added);
    final removed = _changes.fold(0, (sum, change) => sum + change.removed);
    final settings = widget.settings.value;
    final visible = _visible;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space7,
            WsMetrics.space5,
            WsMetrics.space7,
            WsMetrics.space3,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              ?_header(repository),
              const SizedBox(height: WsMetrics.space3),
              _toolbar(context),
              const SizedBox(height: WsMetrics.space3),
              Text(
                '${_changes.length} file${_changes.length == 1 ? '' : 's'} · '
                '+$added −$removed',
                style: TextStyle(
                  color: context.ws.textFaint,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: LayoutBuilder(
            builder: (context, box) {
              final stack = ValueListenableBuilder(
                valueListenable: widget.state.diff.comments,
                builder: (context, saved, _) => StackedDiff(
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
              );
              if (!settings.fileTree) return stack;
              return Row(
                children: [
                  Expanded(child: stack),
                  SizedBox(width: box.maxWidth * 0.4, child: _tree(context)),
                ],
              );
            },
          ),
        ),
      ],
    );
  }
}
