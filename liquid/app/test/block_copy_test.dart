import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();
  String? copied;
  var change = 0;

  setUp(() {
    copied = null;
    writeClipboard = (text) async {
      copied = text;
      change++;
    };
    readClipboard = () async => Pasted(text: copied, change: change);
  });

  List<BridgeView> views() => kit.fake.views[kit.page]!;

  Finder handle(BridgeView view) => find.byKey(Key('handle ${view.id}'));

  Future<void> blockAction(
    WidgetTester tester,
    BridgeView view,
    String action,
  ) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(ValueKey(view.id))),
    );
    await tester.pumpAndSettle();
    await mouse.moveTo(tester.getCenter(handle(view)));
    await tester.pumpAndSettle();
    await tap(tester, handle(view));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text(action)),
    );
    await mouse.removePointer();
  }

  Future<void> pasteIn(WidgetTester tester, int index) async {
    await tester.tap(section(index));
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await key(tester, LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  testWidgets('Duplicate puts a copy of a Block right below it', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    final code = views()[1];
    await blockAction(tester, code, 'Duplicate');
    final duplicated = kit.applied(BridgeMutationKind.copyBlock).single;
    expect(
      (duplicated.after, duplicated.source, duplicated.view),
      (code.id, kit.page, code.id),
    );
    final copy = views()[2];
    expect(copy.kind, BridgeBlockKind.code);
    expect(copy.block, isNot(code.block));
    expect(kit.fake.texts[copy.block], 'x');
    expect(views(), hasLength(4));
  });

  testWidgets('Copy, then ⌘V in another Block pastes a copy of it, not its '
      'text', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    final code = views()[1];
    await blockAction(tester, code, 'Copy');
    expect(copied, 'x');
    await pasteIn(tester, 0);
    final pasted = kit.applied(BridgeMutationKind.copyBlock).single;
    expect(
      (pasted.after, pasted.source, pasted.view),
      (views()[0].id, kit.page, code.id),
    );
    expect(editorOf(tester, 0).model.paras.single.text, 'Plan');
    expect(views(), hasLength(4));
  });

  testWidgets('a Block copied and deleted since pastes as text', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const CodePart('x'),
      const TextPart('Ideas'),
    ]);
    await blockAction(tester, views()[1], 'Copy');
    kit.fake.views[kit.page]!.removeAt(1);
    await pasteIn(tester, 0);
    expect(editorOf(tester, 0).model.paras.single.text, 'Planx');
  });
}
