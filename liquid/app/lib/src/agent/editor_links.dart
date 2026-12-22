import 'dart:io';

import '../rust/api/files.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'session_menus.dart' show systemOpen;

const _editorLabels = {
  'cursor': 'Cursor',
  'trae': 'Trae',
  'kiro': 'Kiro',
  'vscode': 'VS Code',
  'vscode-insiders': 'VS Code Insiders',
  'vscodium': 'VSCodium',
  'zed': 'Zed',
  'antigravity': 'Antigravity',
  'idea': 'IntelliJ IDEA',
  'aqua': 'Aqua',
  'clion': 'CLion',
  'datagrip': 'DataGrip',
  'dataspell': 'DataSpell',
  'goland': 'GoLand',
  'phpstorm': 'PhpStorm',
  'pycharm': 'PyCharm',
  'rider': 'Rider',
  'rubymine': 'RubyMine',
  'rustrover': 'RustRover',
  'webstorm': 'WebStorm',
  'file-manager': 'File Manager',
  'devin': 'Devin',
};

String editorName(String id) => _editorLabels[id] ?? id;

const _jetBrains = {
  'idea': 'IU',
  'aqua': 'QA',
  'clion': 'CL',
  'datagrip': 'DB',
  'dataspell': 'DS',
  'goland': 'GO',
  'phpstorm': 'PS',
  'pycharm': 'PY',
  'rider': 'RD',
  'rubymine': 'RM',
  'rustrover': 'RR',
  'webstorm': 'WS',
};

const _vsCode = {'cursor', 'vscode', 'vscode-insiders', 'vscodium'};

bool _remoteCapable(String editor) =>
    _vsCode.contains(editor) ||
    editor == 'zed' ||
    _jetBrains.containsKey(editor);

String _plainPath(String path) =>
    '/${path.replaceAll('\\', '/').replaceFirst(RegExp('^/+'), '')}';

String _encodedPath(String path) =>
    _plainPath(path).split('/').map(Uri.encodeComponent).join('/');

String remoteEditorUrl(
  String editor,
  BridgeRemoteOpenTarget target,
  String path, {
  required bool file,
}) {
  final user = target.username;
  if (_jetBrains[editor] case final code?) {
    return 'jetbrains://gateway/ssh/environment?'
        'h=${Uri.encodeQueryComponent(target.host)}&launchIde=true&'
        'ideHint=$code&projectHint=${Uri.encodeQueryComponent(_plainPath(path))}'
        '${user == null ? '' : '&u=${Uri.encodeQueryComponent(user)}'}';
  }
  if (editor == 'zed') {
    final login = user == null ? '' : '${Uri.encodeComponent(user)}@';
    final drive = RegExp('^[A-Za-z]:');
    return 'zed://ssh/$login${Uri.encodeComponent(target.host)}'
        '${_encodedPath(path.replaceFirst(drive, ''))}';
  }
  final authority = user == null ? target.host : '$user@${target.host}';
  return '$editor://vscode-remote/ssh-remote+'
      '${Uri.encodeComponent(authority)}${_encodedPath(path)}'
      '${file ? ':1:1' : '?windowId=_blank'}';
}

typedef _Route = ({BridgeRemoteOpenTarget target, String folder, String place});

Future<EditorLinks?> threadEditors(SessionState state) async {
  final session = state.thread.session;
  if (session == null) return null;
  final address = state.thread.address;
  try {
    return await EditorLinks.read(
      session,
      local: address == null,
      computer: state.hostOf(null),
      place: address == null ? null : state.hostLabel?.call(address),
    );
  } on Object catch (error) {
    state.notify(NoticeLevel.warning, 'Could not list the editors: $error');
    return null;
  }
}

Future<void> openInFavorite(
  SessionState state,
  String? favorite, {
  String? path,
}) async {
  final links = await threadEditors(state);
  if (links == null) return;
  final editor = links.preferred(favorite, file: path != null);
  if (editor == null) {
    state.notify(
      NoticeLevel.warning,
      links.unavailable ?? 'No installed editors found',
    );
    return;
  }
  await links.openWith(state, editor, path: path);
}

class EditorLinks {
  const EditorLinks._(this._session, this.editors, {this.unavailable})
    : _route = null;

  const EditorLinks._remote(this._session, this.editors, _Route route)
    : _route = route,
      unavailable = null;

  final SessionBackend _session;
  final List<String> editors;
  final String? unavailable;
  final _Route? _route;
  static bool _hinted = false;

  static Future<EditorLinks> read(
    SessionBackend session, {
    required bool local,
    HostBackend? computer,
    String? place,
  }) async {
    if (local) return EditorLinks._(session, await session.editors());
    final where = place ?? 'this machine';
    final shell = await session.fileShell();
    final target = shell.remoteTargets.firstOrNull;
    if (target == null) {
      return EditorLinks._(
        session,
        const [],
        unavailable: 'No SSH route to $where',
      );
    }
    final editors = await computer?.editors() ?? const <String>[];
    return EditorLinks._remote(
      session,
      [...editors.where(_remoteCapable)],
      (target: target, folder: shell.folder, place: where),
    );
  }

  String? preferred(String? saved, {bool file = false}) =>
      editors.contains(saved)
      ? saved
      : editors
            .where((editor) => !file || editor != 'file-manager')
            .firstOrNull;

  Future<void> openWith(
    SessionState state,
    String editor, {
    String? path,
  }) async {
    try {
      state.notify(NoticeLevel.info, await open(editor, path: path));
    } on Object catch (error) {
      state.notify(
        NoticeLevel.error,
        'Could not open ${path ?? 'the folder'} in ${editorName(editor)}: '
        '$error',
      );
    }
  }

  Future<String> open(String editor, {String? path}) async {
    final opened = 'Opened in ${editorName(editor)}';
    final route = _route;
    if (route == null) {
      await (path == null
          ? _session.openInEditor(editor)
          : _session.openPath(path, editor, reveal: false));
      return opened;
    }
    final url = remoteEditorUrl(
      editor,
      route.target,
      path == null ? route.folder : '${route.folder}/$path',
      file: path != null,
    );
    final result = await systemOpen(url);
    if (result.exitCode != 0) {
      throw ProcessException('open', [url], '${result.stderr}'.trim());
    }
    if (_hinted) return opened;
    _hinted = true;
    return '$opened. Opens over SSH. Needs your key on ${route.place}';
  }
}
