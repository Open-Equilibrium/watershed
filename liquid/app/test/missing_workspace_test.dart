import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/workspace/missing_workspace.dart';

import 'focus_kit.dart';

const path = '/Liquid/Workspace/replica.db';

void main() {
  testWidgets('a missing file shows where it was and the two actions', (
    tester,
  ) async {
    await pumpApp(
      tester,
      MissingWorkspace(path: path, onChoose: () {}, onStartNew: () {}),
    );
    expectOne(find.text(path));
    expectOne(find.widgetWithText(PrimaryButton, 'Choose the file…'));
    expectOne(
      find.widgetWithText(SecondaryButton, 'Start a new, empty Workspace'),
    );
  });

  testWidgets('choosing the file hands over to the picker', (tester) async {
    var chosen = 0;
    await pumpApp(
      tester,
      MissingWorkspace(path: path, onChoose: () => chosen++, onStartNew: () {}),
    );
    await tap(tester, find.text('Choose the file…'));
    expect(chosen, 1);
  });

  testWidgets(
    'starting a new Workspace asks first, and only confirming starts it',
    (tester) async {
      var started = 0;
      await pumpApp(
        tester,
        MissingWorkspace(
          path: path,
          onChoose: () {},
          onStartNew: () => started++,
        ),
      );
      await tap(
        tester,
        find.widgetWithText(SecondaryButton, 'Start a new, empty Workspace'),
      );
      expectOne(find.text('Start a new, empty Workspace?'));
      await tap(tester, find.text('Cancel'));
      expect(started, 0);

      await tap(
        tester,
        find.widgetWithText(SecondaryButton, 'Start a new, empty Workspace'),
      );
      await tap(
        tester,
        find.widgetWithText(DangerButton, 'Start a new, empty Workspace'),
      );
      expect(started, 1);
    },
  );
}
