import 'package:flutter/material.dart';

import 'confirm_danger.dart';
import 'lookup.dart';
import 'workspace_state.dart';

Future<void> deletePageAsked(
  BuildContext context,
  WorkspaceState state,
  String area,
  String page,
) async {
  final subpages = state.branchOf(area, page).length - 1;
  if (subpages > 0) {
    final title = state.pages(area).value.byId(page)?.title;
    final confirmed = await confirmDanger(
      context,
      title: 'Delete the Page “${titled(title)}”?',
      action: 'Delete Page',
      text:
          'Its $subpages ${subpages == 1 ? 'subpage goes' : 'subpages go'} '
          'with it. Undo brings them back.',
    );
    if (!confirmed || !context.mounted) return;
  }
  await state.deletePage(area, page);
}
