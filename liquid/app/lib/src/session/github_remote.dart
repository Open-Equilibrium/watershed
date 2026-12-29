import '../rust/api/source.dart';

final _named = RegExp(r'^([A-Za-z0-9_-]+)/([A-Za-z0-9._-]+?)(?:\.git)?$');
final _remote = RegExp(
  r'^(?:[a-z][a-z0-9+.-]*://)?(?:[^@/\s]+@)?(?:ssh\.)?github\.com(?::\d+)?[:/]'
  r'([A-Za-z0-9_-]+)/([A-Za-z0-9._-]+?)(?:\.git)?/?$',
  caseSensitive: false,
);

BridgeSourceRepository? _of(RegExpMatch? match) => match == null
    ? null
    : BridgeSourceRepository(owner: match[1]!, name: match[2]!);

BridgeSourceRepository? githubRemoteOf(String? remote) =>
    _of(_remote.firstMatch(remote?.trim() ?? ''));

BridgeSourceRepository? repositoryOf(String text) =>
    _of(_named.firstMatch(text.trim())) ?? githubRemoteOf(text);

String keyOf(BridgeSourceRepository repository) =>
    '${repository.owner}/${repository.name}'.toLowerCase();

final _url = RegExp(
  r'^([a-z][a-z0-9+.-]*)://(?:[^@/\s]+@)?([^:/\s]+)(?::(\d+))?/+(.+?)(?:\.git)?/?$',
  caseSensitive: false,
);
final _scp = RegExp(r'^(?:[^@/\s]+@)?([^:/\s]+):/*(.+?)(?:\.git)?/?$');
const _usualPorts = {'https': '443', 'http': '80', 'ssh': '22'};

String githubKeyOf(BridgeSourceRepository repository) =>
    'github.com/${keyOf(repository)}';

String? remoteKeyOf(String? remote) {
  if (githubRemoteOf(remote) case final repository?) {
    return githubKeyOf(repository);
  }
  final written = remote?.trim() ?? '';
  if (_url.firstMatch(written) case final url?) {
    final port = url[3];
    final usual = port == null || port == _usualPorts[url[1]!.toLowerCase()];
    return '${url[2]!.toLowerCase()}${usual ? '' : ':$port'}/${url[4]}';
  }
  final scp = _scp.firstMatch(written);
  return scp == null ? null : '${scp[1]!.toLowerCase()}/${scp[2]}';
}
