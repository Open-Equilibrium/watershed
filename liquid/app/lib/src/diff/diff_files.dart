import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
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
  String? selectedFile;
  ReviewDraft? commentDraft;

  DiffSettingsController get diffSettings;

  List<BridgeFileChange> get changes;

  bool sameHunk(String path, int from, int to) => true;

  @override
  void dispose() {
    diffScroll.dispose();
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

  Widget withTree({
    required bool show,
    required List<BridgeFileChange> Function() files,
    required Widget stack,
    Iterable<String> unchanged = const [],
    List<Widget> above = const [],
    String? selected,
  }) => LayoutBuilder(
    builder: (context, box) {
      if (!show) return stack;
      bool hidden(FileRow row) => folded.any(
        (folder) =>
            row.folder.startsWith('$folder/') ||
            (row.path != null && row.folder == folder),
      );
      return Row(
        children: [
          Expanded(child: stack),
          SizedBox(
            width: box.maxWidth * 0.4,
            child: DecoratedBox(
              decoration: BoxDecoration(
                border: Border(left: BorderSide(color: context.ws.border)),
              ),
              child: ListView(
                padding: const .all(WsMetrics.space3),
                children: [
                  ...above,
                  for (final row in fileTree(files(), unchanged: unchanged))
                    if (!hidden(row))
                      FileTile(
                        row: row,
                        selected:
                            row.path != null &&
                            row.path == (selected ?? selectedFile),
                        folded: folded.contains(row.folder),
                        onTap: reveal,
                        onFold: toggleFolder,
                      ),
                ],
              ),
            ),
          ),
        ],
      );
    },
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
