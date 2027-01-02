import 'dart:async';

import 'package:flutter/material.dart';

import '../session/session_state.dart';
import '../controls.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'diff_model.dart';
import 'diff_settings.dart';
import 'file_tile.dart';
import 'review_comments.dart';
import 'stacked_diff.dart';
import 'test_files.dart';
import '../owns.dart';

final _selections = Expando<Map<(Object, String), ReviewDraft>>();

mixin DiffFiles<T extends StatefulWidget> on State<T>, Owns<T> {
  final collapsed = <String>{};
  final folded = <String>{};
  final fileKeys = <String, GlobalKey>{};
  late final diffScroll = own(ScrollController());
  late final filesFocus = own(FocusNode(debugLabel: 'files'));
  var generation = 0;
  String? selectedFile;

  DiffSettingsController get diffSettings;

  List<BridgeFileChange> get changes;

  Iterable<String> get unchangedFiles => const [];

  String? get shownFile => selectedFile;

  Iterable<String> get walkedFiles => stackedFiles.map((change) => change.path);

  bool sameHunk(String path, int from, int to) => true;

  List<BridgeFileChange> get withoutHiddenTests => [
    for (final change in changes)
      if (!diffSettings.value.hideTestFiles || !isTestFile(change.path)) change,
  ];

  List<BridgeFileChange> get stackedFiles => withoutHiddenTests;

  int get testCount =>
      changes.where((change) => isTestFile(change.path)).length;

  void reveal(String path) {
    setState(() => selectedFile = path);
    showFile(path);
  }

  void showFile(String path) {
    if (stackedFiles.any((change) => change.path == path)) {
      scrollToRow(this, diffScroll, fileKeys.putIfAbsent(path, GlobalKey.new));
    }
  }

  Widget withFileKeys({
    Map<ShortcutActivator, VoidCallback> more = const {},
    required Widget child,
  }) => CallbackShortcuts(
    bindings: {
      ...Fixed.previousOrNextFile.bind([() => _move(-1), () => _move(1)]),
      ...Fixed.foldFolder.bind([_fold, _unfold]),
      ...more,
    },
    child: Focus(focusNode: filesFocus, child: child),
  );

  void _move(int step) {
    final files = [...walkedFiles];
    if (files.isEmpty) return;
    final index = files.indexWhere((path) => path == shownFile);
    final next = (index < 0 ? (step > 0 ? -1 : files.length) : index) + step;
    if (next >= 0 && next < files.length) reveal(files[next]);
  }

  String get _shownFolder {
    final path = shownFile;
    if (path == null || !path.contains('/')) return '';
    return path.substring(0, path.lastIndexOf('/'));
  }

  void _fold() {
    if (_shownFolder.isNotEmpty) setState(() => folded.add(_shownFolder));
  }

  void _unfold() {
    final folder = _shownFolder;
    setState(
      () => folded.removeWhere(
        (folded) => folder == folded || folder.startsWith('$folded/'),
      ),
    );
  }

  void toggleFile(String path) => _toggle(collapsed, path);

  void toggleFolder(String folder) => _toggle(folded, folder);

  void _toggle(Set<String> closed, String path) => setState(() {
    if (!closed.remove(path)) closed.add(path);
  });

  void changeDiff(DiffSettings settings) =>
      unawaited(diffSettings.change(settings));

  DiffComments commentsOn({
    required SessionState state,
    required Object owner,
    required ReviewSection section,
    required List<BridgeReviewComment> comments,
    required ValueChanged<BridgeReviewComment> onSubmit,
    required ValueChanged<BridgeReviewComment> onDelete,
    String submitLabel = 'Comment',
    String? note,
    bool alreadyPlaced = false,
  }) {
    final key = (owner, section.id);
    final selections = _selections[state] ??= {};
    void end() => setState(() => selections.remove(key));
    return DiffComments(
      comments: comments,
      draft: selections[key],
      alreadyPlaced: alreadyPlaced,
      section: section,
      submitLabel: submitLabel,
      note: note,
      text: (state.lineTexts, key),
      onSelect: (path, lines, index, {required extend}) => setState(() {
        final draft = selections[key];
        final anchor = extend && draft?.path == path
            ? draft?.anchorOn(lines)
            : null;
        final from = anchor != null && sameHunk(path, anchor, index)
            ? anchor
            : index;
        selections[key] = ReviewDraft(section.id, path, lines, from, index);
      }),
      onCancel: end,
      onSubmit: (comment) {
        onSubmit(comment);
        end();
      },
      onDelete: onDelete,
    );
  }

  Widget collapseToggle(List<BridgeFileChange> files) {
    final all =
        files.isNotEmpty &&
        files.every((change) => collapsed.contains(change.path));
    return DiffToggle(
      label: all ? 'Expand all files' : 'Collapse all files',
      on: false,
      action: true,
      onTap: () => setState(() {
        if (all) {
          collapsed.clear();
        } else {
          collapsed.addAll(files.map((change) => change.path));
        }
      }),
    );
  }

  Widget layoutChoice() => Segments(
    options: const [
      (DiffLayout.stacked, 'Stacked'),
      (DiffLayout.split, 'Split'),
    ],
    selected: diffSettings.value.layout,
    onSelect: (layout) =>
        changeDiff(diffSettings.value.copyWith(layout: layout)),
  );

  Iterable<FileRow> treeOf(List<BridgeFileChange> files) =>
      fileTree(files, unchanged: unchangedFiles).where(
        (row) => !folded.any(
          (folder) =>
              row.folder.startsWith('$folder/') ||
              (row.path != null && row.folder == folder),
        ),
      );

  Widget withTree({
    bool show = true,
    required List<BridgeFileChange> files,
    required Widget stack,
    List<Widget> above = const [],
    bool marksFocus = true,
  }) => Row(
    crossAxisAlignment: .stretch,
    children: [
      Expanded(flex: 3, child: stack),
      if (show)
        Expanded(
          flex: 2,
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border(left: BorderSide(color: context.ws.border)),
            ),
            child: ListView(
              padding: const .all(WsMetrics.space3),
              children: [
                ...above,
                for (final row in treeOf(files))
                  FileTile(
                    row: row,
                    selected: row.path != null && row.path == shownFile,
                    folded: folded.contains(row.folder),
                    focus: filesFocus,
                    marksFocus: marksFocus,
                    onTap: reveal,
                    onFold: toggleFolder,
                  ),
              ],
            ),
          ),
        ),
    ],
  );

  Widget? testsToggle({required String shown}) {
    if (testCount == 0) return null;
    final settings = diffSettings.value;
    final hidden = settings.hideTestFiles;
    return DiffToggle(
      label: hidden ? shown : 'Hide test files',
      on: hidden,
      onTap: () => changeDiff(settings.copyWith(hideTestFiles: !hidden)),
    );
  }
}
