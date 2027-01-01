import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../shortcuts/paste_keys.dart';
import '../theme/icons.dart';
import '../workspace/media_block.dart';
import '../workspace/paste.dart';
import '../workspace/workspace_state.dart' show SourcePlatform;
import 'file_mentions.dart';

class const ComposerIntake(
  final SessionState _state, {
  required final FocusNode? focus,
  required final TextEditingController? Function() draft,
  required final ValueChanged<String> insert,
}) {
  bool get takesFolders => _state.viewAddress == null;

  void _mentionFolders(List<String> folders) {
    if (folders.isEmpty) return;
    if (!takesFolders) {
      _state.notify(
        .error,
        'Folders can only be referenced on a server running on this computer',
      );
      return;
    }
    for (final folder in folders) {
      final value = draft()?.value;
      if (value == null) return;
      final caret = value.selection.isValid
          ? value.selection.start
          : value.text.length;
      final apart = caret == 0 || value.text[caret - 1].trim().isEmpty;
      insert('${apart ? '' : ' '}${fileMention(folder)} ');
    }
  }

  Future<void> pickFolder() async {
    final drafts = _state.composerDrafts;
    final key = drafts.key;
    final String? folder;
    try {
      folder = await SourcePlatform.pickFolder();
    } on Object {
      _state.notify(.error, 'Couldn’t open the folder picker');
      return;
    }
    if (folder != null && drafts.key == key) _mentionFolders([folder]);
  }

  Future<void> pickFiles() => _add(MediaPlatform.pickFiles());

  bool watchPaste(KeyEvent event) {
    if (event is KeyDownEvent && isPaste(event) && (focus?.hasFocus ?? false)) {
      unawaited(_add(_clipboardFiles()));
    }
    return false;
  }

  Future<List<MediaSource>> _clipboardFiles() async {
    final drafts = _state.composerDrafts;
    final key = drafts.key;
    final Pasted pasted;
    try {
      pasted = await readClipboard();
    } on Object {
      _state.notify(.error, 'Liquid could not read the clipboard');
      return const [];
    }
    if (pasted.skippedNotice case final told?) _state.notify(.error, told);
    final (:files, :folders) = _sorted(pasted.files);
    if (drafts.key == key) _mentionFolders(folders);
    return [
      if (pasted.image case final image?) .bytes('Pasted image.png', image),
      ...await _sources(files),
    ];
  }

  void takeRequested() {
    final paths = _state.attachPaths.value;
    if (paths.isEmpty) return;
    _state.attachPaths.value = const [];
    final (:files, :folders) = _sorted(paths);
    _mentionFolders(folders);
    if (files.isNotEmpty) unawaited(_add(_sources(files)));
  }

  Future<List<MediaSource>> _sources(List<String> paths) =>
      sourcesOfPaths(paths, (problem) => _state.notify(.error, problem));

  ({List<String> files, List<String> folders}) _sorted(List<String> paths) {
    final files = <String>[];
    final folders = <String>[];
    for (final path in paths) {
      (FileSystemEntity.isDirectorySync(path) ? folders : files).add(path);
    }
    return (files: files, folders: folders);
  }

  Future<void> _add(Future<List<MediaSource>> sources) async {
    final refused = await _state.composerDrafts.attachments.add(
      sources,
      _state.composerEnvironment,
    );
    for (final reason in refused) {
      _state.notify(.error, reason);
    }
  }
}

class const AttachButton({super.key, required final ComposerIntake intake})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => intake.takesFolders
      ? MenuButton<VoidCallback>(
          icon: LucideIcons.paperclip,
          tooltip: 'Attach files or a folder',
          above: true,
          onSelected: (pick) => pick(),
          entries: (choose) => [
            MenuRow(
              label: 'Files…',
              icon: LucideIcons.file,
              onTap: () => choose(() => unawaited(intake.pickFiles())),
            ),
            MenuRow(
              label: 'Folder…',
              icon: LucideIcons.folder,
              onTap: () => choose(() => unawaited(intake.pickFolder())),
            ),
          ],
        )
      : LiquidIconButton(
          icon: LucideIcons.paperclip,
          tooltip: 'Attach files',
          onPressed: () => unawaited(intake.pickFiles()),
        );
}
