import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/git_scope_notice.dart';

import 'focus_kit.dart';

void main() {
  testWidgets('an empty Git scope says what is missing and how to add it', (
    tester,
  ) async {
    await pumpApp(
      tester,
      const Scaffold(
        body: GitScopeNotice(
          title: 'No trackers to read',
          detail: 'Add a project whose remote is on a supported tracker.',
        ),
      ),
    );
    expectOne(find.text('No trackers to read'));
    expectOne(
      find.text('Add a project whose remote is on a supported tracker.'),
    );
  });
}
