import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

Finder inSidebar(Finder finder) => inside(find.byType(Sidebar), finder);

void main() {
  testWidgets('a Page takes an emoji or an icon beside its title, shown in the '
      'Explorer and the breadcrumb, and loses it on Remove', (tester) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('October')]);
    List<String?> icons() => [
      for (final mutation in kit.fake.applied)
        if (mutation.kind == BridgeMutationKind.setPageIcon) mutation.text,
    ];

    await tap(tester, find.byKey(const Key('add page icon')));
    await typeInto(tester, find.byKey(const Key('icon search')), 'mon');
    expectNone(find.text('🏠'));
    await tap(tester, find.text('💰').last);
    expect(icons(), ['💰']);
    expectOne(inSidebar(find.text('💰')));
    expectOne(inside(find.byKey(const Key('page-header')), find.text('💰')));

    await tap(tester, find.byKey(const Key('page icon')));
    expectOne(find.byKey(const ValueKey('icon Recent 💰')));
    await tap(tester, find.text('Icons'));
    await tap(tester, find.byKey(const ValueKey('icon Icons lucide:rocket')));
    expect(icons().last, 'lucide:rocket');

    await tap(tester, find.byKey(const Key('page icon')));
    await tap(tester, find.text('Remove'));
    expect(icons().last, '');
    expectNone(inSidebar(find.text('💰')));
  });
}
