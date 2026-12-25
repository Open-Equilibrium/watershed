import 'package:flutter/material.dart';

import 'confirm_danger.dart';
import 'lookup.dart';
import 'page_template.dart';
import 'workspace_state.dart';

Future<void> deletePageAsked(
  BuildContext context,
  WorkspaceState state,
  String area,
  String page,
) async {
  final subpages = state.branchOf(area, page).length - 1;
  final entry = state.pages(area).value.byId(page);
  final template = entry?.template ?? false;
  final String? shown;
  try {
    shown = template ? await shownOnRows(state, page) : null;
  } on Object catch (error) {
    state.readFailed(error);
    return;
  }
  if (!context.mounted) return;
  final what = template ? 'template' : 'Page';
  final goes = [
    ?shown,
    if (subpages > 0)
      'Its $subpages ${subpages == 1 ? 'subpage goes' : 'subpages go'} with it.',
  ];
  if (goes.isNotEmpty) {
    final confirmed = await confirmDanger(
      context,
      title: 'Delete the $what “${titled(entry?.title)}”?',
      action: 'Delete $what',
      text: '${goes.join(' ')} Undo brings them back.',
    );
    if (!confirmed || !context.mounted) return;
  }
  await state.deletePage(area, page);
}
