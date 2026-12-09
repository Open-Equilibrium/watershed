import 'package:flutter/material.dart';

import '../controls.dart';
import 'workspace_state.dart';

Future<void> deletePageAsked(
  BuildContext context,
  WorkspaceState state,
  String area,
  String page,
) async {
  final subpages = state.branchOf(area, page).length - 1;
  if (subpages > 0) {
    final title = state
        .pages(area)
        .value
        .where((known) => known.id == page)
        .firstOrNull
        ?.title;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => DangerDialog(
        title:
            'Delete the Page “${title?.isEmpty ?? true ? 'Untitled' : title}”?',
        action: 'Delete Page',
        children: [
          Text(
            'Its $subpages ${subpages == 1 ? 'subpage goes' : 'subpages go'} '
            'with it. Undo brings them back.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true || !context.mounted) return;
  }
  await state.deletePage(area, page);
}
