import 'package:flutter/material.dart';

import '../menu.dart';
import '../search_menu.dart';
import '../session/backend.dart';
import '../theme/icons.dart';

const _page = 50;

class const FilePicker({
  super.key,
  required final GitBackend git,
  required final ValueChanged<String> onOpen,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  Future<Found> _read(String typed, int limit) async {
    final found = await git.searchEntries(typed.trim(), limit);
    return Found([
      for (final entry in found)
        if (!entry.directory) _row(entry.path),
    ], more: found.length < limit ? null : () => _read(typed, limit + _page));
  }

  MenuRow _row(String path) {
    final slash = path.lastIndexOf('/');
    return MenuRow(
      icon: LucideIcons.file,
      label: path.substring(slash + 1),
      detail: slash < 0 ? null : path.substring(0, slash),
      onTap: () => onOpen(path),
    );
  }

  @override
  Widget build(BuildContext context) => SearchPalette(
    key: const Key('file picker panel'),
    width: 560,
    menu: SearchMenu(
      searchKey: const Key('file picker'),
      hint: 'Search files…',
      empty: 'No files yet',
      failed: (_) => 'The files could not be searched.',
      roomy: true,
      onClose: onClose,
      find: (typed) => .later(() => _read(typed, _page)),
    ),
  );
}
