import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import 'core_kit.dart';

void main() {
  testWidgets('Redo queued behind Undo removes the Section again', (t) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(t, const [TextPart('Plan'), TextPart('Other')]);
    kit.change(mutation(.removeView, page: kit.page, view: kit.views.last.id));
    await t.pumpAndSettle();
    final held = kit.core.holds['undo'] = Completer<void>();
    final undo = kit.workspace.undo();
    final redo = kit.workspace.redo();
    held.complete();
    await Future.wait([undo, redo]);
    await t.pumpAndSettle();
    expect(kit.texts, ['Plan']);
  });

  testWidgets('Undo takes back what was there when it was asked for, not the '
      'text typed after it', (tester) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, const [TextPart('Plan'), TextPart('Other')]);
    kit.change(mutation(.removeView, page: kit.page, view: kit.views[1].id));
    await tester.pumpAndSettle();
    expect(kit.views, hasLength(1));
    await place(tester, 0, (para: 0, offset: 4));
    final held = kit.core.holds['undo'] = Completer<void>();
    final undo = kit.workspace.undo();
    await tester.pump(const Duration(milliseconds: 50));
    strike(tester, 's');
    await tester.pump(const Duration(milliseconds: 100));
    held.complete();
    await undo;
    await tester.pumpAndSettle();
    expect(kit.views, hasLength(2), reason: 'the removed Section is back');
    expect(kit.texts.first, 'Plans', reason: 'the typed letter stays');
  });

  testWidgets('text typed while a long Undo is under way is saved before it '
      'ends', (tester) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    final held = kit.core.holds['undo'] = Completer<void>();
    final undo = kit.workspace.undo();
    await tester.pump(const Duration(milliseconds: 50));
    strike(tester, 's');
    await tester.pump(const Duration(milliseconds: 100));
    expect(kit.texts.first, 'Plan');
    await tester.pump(const Duration(seconds: 1));
    expect(kit.texts.first, 'Plans');
    held.complete();
    await undo;
    await tester.pumpAndSettle();
  });
}
