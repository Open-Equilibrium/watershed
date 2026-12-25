import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/moved_rows_notice.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'core_kit.dart';
import 'shared_state.dart';

const _notice =
    'Pull requests and Issues now open from GitHub repository Sources in the Library.';

void main() {
  final kit = CoreKit(statusBar: true);

  setUp(() {
    giveBackAfterTest();
    movedRowsNotice.restore(null);
  });

  testWidgets('a GitHub project offers Add repositories… once on this device, '
      'with the dialog opening on its GitHub projects checked', (tester) async {
    final saved = <Map<String, Object?>>[];
    movedRowsNotice.saveTo = (json) async => saved.add(json);
    addTearDown(() => movedRowsNotice.saveTo = null);
    final first = FakeAgentHost()..gitProjectList = [acmeGitProject];
    await kit.show(tester, const [], session: SessionState(first));
    await tester.pumpAndSettle();

    expectOne(find.text(_notice));
    await tap(tester, find.byKey(const Key('status open')));
    expectOne(find.byKey(const Key('add repository dialog')));
    expect(
      tester.getSemantics(find.byKey(const Key('repository acme/api'))),
      isSemantics(label: 'acme/api, on This Mac', isChecked: true),
    );
    expect(saved, [
      {'noticed': true},
    ]);

    movedRowsNotice.restore({'noticed': true});
    final again = FakeAgentHost()..gitProjectList = [acmeGitProject];
    await kit.show(tester, const [], session: SessionState(again));
    await tester.pumpAndSettle();
    expectNone(find.text(_notice));
  });

  testWidgets('the notice and the dialog agree on which remotes are GitHub '
      'repositories', (tester) async {
    final host = FakeAgentHost()
      ..gitProjectList = const [
        BridgeHostProject(
          root: '/work/tools',
          title: 'tools',
          remoteUrl: 'git@github.com:mona_corp/tools.git',
        ),
        BridgeHostProject(
          root: '/work/web',
          title: 'web',
          remoteUrl: 'ssh://git@ssh.github.com:443/acme/web.git',
        ),
        BridgeHostProject(
          root: '/work/mirror',
          title: 'mirror',
          remoteUrl: 'https://gitlab.example/github.com/acme/mirror.git',
        ),
      ];
    await kit.show(tester, const [], session: SessionState(host));
    await tester.pumpAndSettle();

    await tap(tester, find.byKey(const Key('status open')));
    expectOne(find.text('mona_corp/tools'));
    expectOne(find.text('acme/web'));
    expectNone(find.text('acme/mirror'));
  });

  testWidgets('a remote on another host that only names github.com in its '
      'path is not a GitHub project', (tester) async {
    final host = FakeAgentHost()
      ..gitProjectList = const [
        BridgeHostProject(
          root: '/work/mirror',
          title: 'mirror',
          remoteUrl: 'https://gitlab.example/github.com/acme/mirror.git',
        ),
      ];
    await kit.show(tester, const [], session: SessionState(host));
    await tester.pumpAndSettle();
    expectNone(find.text(_notice));
  });

  testWidgets('without a GitHub project the notice is not offered', (
    tester,
  ) async {
    final host = FakeAgentHost()..gitProjectList = [acmeGitLabProject];
    await kit.show(tester, const [], session: SessionState(host));
    await tester.pumpAndSettle();
    expectNone(find.text(_notice));
  });
}
