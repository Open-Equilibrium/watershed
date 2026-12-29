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

final _anyRemote = RegExp(
  r'^(?:[a-z][a-z0-9+.-]*://)?(?:[^@/\s]+@)?([^:/\s]+)(?::\d+)?[:/](.+?)(?:\.git)?/?$',
  caseSensitive: false,
);

String githubKeyOf(BridgeSourceRepository repository) =>
    'github.com/${keyOf(repository)}';

String? remoteKeyOf(String? remote) {
  if (githubRemoteOf(remote) case final repository?) {
    return githubKeyOf(repository);
  }
  final match = _anyRemote.firstMatch(remote?.trim() ?? '');
  return match == null ? null : '${match[1]}/${match[2]}'.toLowerCase();
}
