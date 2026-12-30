import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';
import 'css_kit.dart';

const _view =
    '<main><div onContextMenu={(e) => e.preventDefault()}>'
    '<input className="kept" defaultValue="word" />'
    '<textarea className="lines" defaultValue="ab" onKeyDown={(e) => { if (e.key === "Enter") e.preventDefault(); }} />'
    '<div className="still" tabIndex={0} onMouseDown={(e) => e.preventDefault()} /></div>'
    '<input className="free" defaultValue="word" /></main>';

void main() {
  final apps = LiveApps()..start();
  const mac = TargetPlatformVariant(<TargetPlatform>{.macOS});

  testWidgets('what an App refuses does not happen', variant: mac, (
    tester,
  ) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async =>
          call.method == 'Clipboard.hasStrings' ? {'value': true} : null,
    );
    final app = await apps.open(
      tester,
      _view,
      css: 'input, textarea, .still { display: block; width: 100px; height: 40px; }',
    );
    await app.press('lines');
    await app.keys([LogicalKeyboardKey.enter]);
    expect(find.text('ab'), findsOneWidget);
    await app.press('still');
    expect(app.page.input.focusOf(app.box('still')).hasFocus, isFalse);
    for (final (presses, menus) in [
      (['kept'], 0),
      (['free', 'kept'], 0),
      (['kept', 'free'], 1),
    ]) {
      for (final name in presses) {
        await tester.tapAt(
          app.rect(app.box(name)).center,
          buttons: kSecondaryButton,
          kind: .mouse,
        );
      }
      await app.rest();
      await tester.pumpAndSettle();
      expect(find.text('Paste'), findsNWidgets(menus), reason: '$presses');
    }
  });

  testWidgets(
    'a press between a new tree and its layout is not lost and refused text '
    'goes back',
    (tester) async {
      final kit = CssKit(tester);
      Map<String, Object?> page(int handler) => el('main', 0, 0, [
        el('div', 1, 1, [], {
          'onClick': {'handler': handler},
        }),
        el('input', 2, 1, [], {
          'value': 'abc',
          'onChange': {'handler': 6},
        }),
      ]);
      List<Object?> styles(int height) => [
        {'display': 'block'},
        {'display': 'block', 'height': height},
      ];
      await kit.show(page(7), styles(20));
      kit.answer(page(8), styles(40));
      await tester.idle();
      await tester.tapAt(
        tester.getTopLeft(find.byType(CssView)) + const Offset(5, 10),
      );
      await tester.pump();
      expect(kit.events('onClick').single['y'], 10);
      await tester.enterText(find.byType(TextField), 'abcd');
      await tester.pump();
      final typed = kit.events('onInput').single['sent']! as Map;
      kit.tell({'heard': typed['seq']});
      await tester.pump();
      expect(find.text('abc'), findsOneWidget);
    },
  );

  testWidgets('a reopened App is asked anew and is heard anew', (tester) async {
    final kit = CssKit(tester);
    const styles = [
      {'display': 'block', 'height': 30},
    ];
    Map<String, Object?> tree(List<int> keys, int sent) => {
      ...el('main', 0, 0, [
        for (final (at, key) in keys.indexed)
          {
            ...el('p', at + 1, 0, [], {'key': key}),
            if (at == 0) 'ct': true,
          },
      ]),
      'sent': sent,
    };
    Map<String, Object?> asks(int turn, String text) => {
      'asks': [
        [turn, 0, 'failed', text],
      ],
    };
    await kit.show(tree([7, 2], 1), styles);
    await tester.pump();
    for (var again = 0; again < 2; again++) {
      kit.tell(asks(9, 'before'));
      await tester.pump();
      await tester.pump();
    }
    expect(kit.reported, ['before']);
    kit.answer(tree([7, 2], 2), styles);
    await tester.pump();
    kit.reopen(tree([2, 3], 3), styles);
    await tester.pump();
    kit.answer(tree([2, 3], 4), styles, state: asks(1, 'after'));
    await tester.pump();
    await tester.pump();
    expect(kit.reported, ['before', 'after']);
  });
}
