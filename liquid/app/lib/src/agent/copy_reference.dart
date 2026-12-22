import 'package:flutter/services.dart';

import '../links/thread_link.dart';
import '../session/session_state.dart';
import '../session/turn_scope.dart';
import 'panel_tabs.dart';
import 'right_panels.dart';

typedef CopyReference = ({String name, Future<String> Function() text});

CopyReference? copyReference(SessionState state, RightPanels? panels) {
  final thread = state.thread;
  final session = thread.session;
  if (session == null) return null;
  CopyReference known(String name, String text) =>
      (name: name, text: () async => text);
  CopyReference path(String name, String? inside) => (
    name: name,
    text: () async {
      final folder = (await session.fileShell()).folder;
      return inside == null ? folder : '$folder/$inside';
    },
  );
  final pullRequest = thread.git.value.gitThread
      ? thread.git.value.status.value?.pullRequest?.url
      : null;
  final shown = panels != null && panels.tabs.shown ? panels.active : null;
  switch (shown) {
    case BrowserPanelTab() || ServerPanelTab():
      final address = panels!.addressOf(shown!)?.trim() ?? '';
      if (address.isNotEmpty) return known('browser URL', address);
    case FilePanelTab(path: final file):
      return path('file path', file);
    case SinglePanelTab(kind: PanelKind.files):
      return path('folder path', null);
    case SinglePanelTab(kind: PanelKind.pullRequest):
      return pullRequest == null ? null : known('PR link', pullRequest);
    case SinglePanelTab(kind: PanelKind.diff):
      if (thread.diff.scope.value case OneCommit(:final sha)) {
        return known('commit SHA', sha);
      }
    default:
  }
  return pullRequest == null
      ? threadReference(state)
      : known('PR link', pullRequest);
}

CopyReference? threadReference(SessionState state) {
  final (:environment, :thread) = state.thread.key;
  if (state.thread.session == null || environment == null) return null;
  final link = threadLinkOf((
    environment: environment,
    thread: thread,
    message: null,
  ));
  return link == null ? null : (name: 'thread', text: () async => link);
}

Future<void> copyAndTell(SessionState state, CopyReference reference) async {
  final (:name, :text) = reference;
  try {
    await Clipboard.setData(ClipboardData(text: await text()));
  } on Object {
    state.notify(NoticeLevel.error, 'Failed to copy $name');
    return;
  }
  state.notify(
    NoticeLevel.info,
    '${name[0].toUpperCase()}${name.substring(1)} copied',
  );
}
