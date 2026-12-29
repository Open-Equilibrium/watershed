import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/github_remote.dart';

void main() {
  test('two spellings of a remote are one repository, and only github.com '
      'itself is GitHub', () {
    const github = [
      'git@github.com:mona_corp/tools.git',
      'https://github.com/Mona_Corp/tools',
      'ssh://git@ssh.github.com:443/mona_corp/tools.git',
    ];
    expect(
      {for (final remote in github) remoteKeyOf(remote)},
      {'github.com/mona_corp/tools'},
    );
    const mirror = 'https://user@gitlab.example/github.com/acme/mirror.git';
    expect(githubRemoteOf(mirror), isNull);
    expect(remoteKeyOf(mirror), 'gitlab.example/github.com/acme/mirror');
    expect(
      remoteKeyOf('git@gitlab.example:github.com/acme/mirror'),
      remoteKeyOf(mirror),
    );
    expect(
      {
        for (final remote in const [
          'https://git.example:8443/Org/repo.git',
          'https://git.example:9443/Org/repo',
          'https://git.example/Org/repo',
          'git@git.example:Org/repo.git',
          'https://git.example:443/org/repo',
        ])
          remoteKeyOf(remote),
      },
      {
        'git.example:8443/Org/repo',
        'git.example:9443/Org/repo',
        'git.example/Org/repo',
        'git.example/org/repo',
      },
    );
    expect(remoteKeyOf('/srv/git/mirror.git'), isNull);
    expect(remoteKeyOf(null), isNull);
  });
}
