import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/moved_rows_notice.dart';

import 'fake_backend.dart';
import 'page_kit.dart';

const _notice =
    'Pull requests and Issues now open from GitHub repository Sources in the Library.';

void main() {
  final kit = PageKit(statusBar: true);

  tearDown(() {
    movedRowsNotice
      ..saveTo = null
      ..restore(null);
  });

  testWidgets('a GitHub project offers Add repositories… once on this device, '
      'with the dialog opening on its GitHub projects checked', (tester) async {
    final saved = <Map<String, Object?>>[];
    movedRowsNotice.saveTo = (json) async => saved.add(json);
    final first = FakeAgentHost()..gitProjectList = [acmeGitProject];
    await kit.show(tester, const [], session: SessionState(first));
    await tester.pumpAndSettle();

    expect(find.text(_notice), findsOneWidget);
    await tester.tap(find.byKey(const Key('status open')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('add repository dialog')), findsOneWidget);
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
    expect(find.text(_notice), findsNothing);
  });

  testWidgets('without a GitHub project the notice is not offered', (
    tester,
  ) async {
    final host = FakeAgentHost()..gitProjectList = [acmeGitLabProject];
    await kit.show(tester, const [], session: SessionState(host));
    await tester.pumpAndSettle();
    expect(find.text(_notice), findsNothing);
  });
}
