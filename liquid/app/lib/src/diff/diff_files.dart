import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../opened_field.dart';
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

mixin DiffFiles<T extends StatefulWidget> on State<T> {
  final collapsed = <String>{};
  final folded = <String>{};
  final fileKeys = <String, GlobalKey>{};
  final diffScroll = ScrollController();
  final filesFocus = FocusNode(debugLabel: 'files');
  var generation = 0;
  String? selectedFile;
  ReviewDraft? commentDraft;

  DiffSettingsController get diffSettings;

  List<BridgeFileChange> get changes;

  Iterable<String> get unchangedFiles => const [];

  bool get treeShown => true;

  String? get shownFile => selectedFile;

  String? get walkedFile => treeShown || walkedFiles.contains(shownFile)
      ? shownFile
      : walkedFiles.firstOrNull;

  Iterable<String> get walkedFiles => stackedFiles.map((change) => change.path);

  bool sameHunk(String path, int from, int to) => true;

  @override
  void dispose() {
    diffScroll.dispose();
    filesFocus.dispose();
    super.dispose();
  }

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
    final index = files.indexWhere((path) => path == walkedFile);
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
    required ReviewSection section,
    required List<BridgeReviewComment> comments,
    required ValueChanged<BridgeReviewComment> onSubmit,
    required ValueChanged<BridgeReviewComment> onDelete,
    String submitLabel = 'Comment',
    String? note,
    TextEditingController? text,
  }) => DiffComments(
    comments: comments,
    draft: commentDraft,
    section: section,
    submitLabel: submitLabel,
    note: note,
    text: text,
    onSelect: (path, index, {required extend}) => setState(() {
      letOpenedFieldFocus();
      final from = switch (commentDraft) {
        final draft?
            when extend &&
                draft.section == section.id &&
                draft.path == path &&
                sameHunk(path, draft.anchor, index) =>
          draft.anchor,
        _ => index,
      };
      commentDraft = (
        section: section.id,
        path: path,
        anchor: from,
        end: index,
      );
    }),
    onCancel: () => setState(endComment),
    onSubmit: (comment) {
      onSubmit(comment);
      setState(endComment);
    },
    onDelete: onDelete,
  );

  void endComment() => commentDraft = null;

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
    required List<BridgeFileChange> files,
    required Widget stack,
    List<Widget> above = const [],
    bool marksFocus = true,
  }) => Row(
    crossAxisAlignment: .stretch,
    children: [
      Expanded(flex: 3, child: stack),
      if (treeShown)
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
