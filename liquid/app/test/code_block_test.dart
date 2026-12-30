import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/code_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final code = inside(find.byType(CodeBlock), find.byKey(const Key('code')));

  String codeOf(int index) => kit.codeText(kit.views[index].block);

  TextEditingValue valueOf(String text, [int? offset]) => TextEditingValue(
    text: text,
    selection: .collapsed(offset: offset ?? text.length),
  );

  Future<void> input(WidgetTester tester, TextEditingValue value) async {
    tester.testTextInput.updateEditingValue(value);
    await tester.pumpAndSettle();
  }

  Future<void> caretInCode(WidgetTester tester, int offset) async {
    await tapAndPump(tester, code);
    codeIn(tester, code).selection = .collapsed(offset: offset);
    await tester.pump();
  }

  testWidgets('⏎ keeps the indentation; ⇥ and ⇧⇥ indent lines', (tester) async {
    await kit.show(tester, [const CodePart('if (total) {\n  return 0;')]);
    await caretInCode(tester, 24);

    await key(tester, .enter);
    expect(codeOf(0), 'if (total) {\n  return 0;\n  ');
    await input(tester, valueOf('if (total) {\n  return 0;\n  }', 28));
    expect(codeOf(0), 'if (total) {\n  return 0;\n  }');

    codeIn(tester, code).selection = const TextSelection(
      baseOffset: 16,
      extentOffset: 28,
    );
    await tester.pump();
    await key(tester, .tab);
    expect(codeOf(0), 'if (total) {\n    return 0;\n    }');
    await tester.sendKeyDownEvent(.shiftLeft);
    await pressKeys(tester, [.tab, .tab]);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(codeOf(0), 'if (total) {\nreturn 0;\n}');
    expect(
      linesIn(tester, code).widget.focusNode.hasFocus,
      isTrue,
      reason: 'no move',
    );
  });

  testWidgets('⌫ in an empty Code Block joins it to the Section above, even '
      'if a click comes while that is read', (tester) async {
    await kit.show(tester, [const TextPart('Intro'), const CodePart('')]);
    await caretInCode(tester, 0);
    kit.core.deferReads(.section);
    await key(tester, .backspace);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
    for (final read in [...kit.core.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(kit.core.sectionsOf(kit.page), [
      ['Intro', ''],
    ]);
  });
}
