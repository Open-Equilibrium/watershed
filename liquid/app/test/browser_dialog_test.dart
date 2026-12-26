import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_mini_player.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/rust/api/details.dart';

import 'fake_browser.dart';
import 'focus_kit.dart';
import 'shared_state.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<BrowserDialogAnswer> answers;
  final beside = FocusNode();
  final field = find.byKey(const Key('page dialog answer'));

  BrowserDialog ask(
    BrowserDialogKind kind, {
    String host = 'shop.dev',
    String text = 'Delete the cart?',
    String filled = '',
    bool again = false,
    bool focused = false,
    String? title,
    String? action,
  }) {
    final dialog = BrowserDialog(
      kind: kind,
      host: host,
      text: text,
      filled: filled,
      again: again,
      focused: focused,
      title: title,
      action: action,
    );
    dialog.answered.then(answers.add);
    engine.ask(dialog);
    return dialog;
  }

  Future<void> show(WidgetTester tester, {bool floating = false}) async {
    await sizeWindow(tester, const Size(900, 600));
    answers = [];
    page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    page.openWhenShown(Uri.parse('https://shop.dev/'), mayRelay: false);
    final body = floating
        ? Stack(
            children: [
              BrowserMiniPlayer(
                page: page,
                onDock: () {},
                onClose: () {},
                onError: fail,
              ),
            ],
          )
        : BrowserTab(
            page: page,
            remote: false,
            history: BrowserHistory(),
            servers: ValueNotifier<List<BridgeLocalServer>>(const []),
            onError: fail,
            onInfo: fail,
            onOpenInBrowser: (_) {},
            onAnnotate: (_) {},
          );
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            Expanded(child: body),
            TextField(key: const Key('beside'), focusNode: beside),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a page’s dialog stands over the page only, names its host and '
      'gives the person’s answer', (tester) async {
    await show(tester);
    ask(.alert, text: 'Saved');
    await tester.pumpAndSettle();
    expectOne(find.text('shop.dev'));
    expectOne(find.text('Saved'));
    expectNone(find.text('Cancel'));
    expectNone(find.byType(Checkbox));
    final toolbar = tester.getRect(find.byKey(const Key('browser menu')));
    expect(
      tester.getRect(find.text('shop.dev')).top,
      greaterThan(toolbar.bottom),
    );
    await tap(tester, find.byKey(const Key('browser menu')));
    expectOne(find.text('Hard reload'));
    await key(tester, .escape);
    expect(answers, isEmpty);
    await tap(tester, find.text('OK'));
    expect(answers.single.accept, isTrue);
    expectNone(find.text('Saved'));

    ask(.confirm);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Cancel'));
    expect(answers.last.accept, isFalse);

    ask(.leave);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Stay'));
    expect(answers.last.accept, isFalse);

    ask(.prompt, filled: 'Ada');
    await tester.pumpAndSettle();
    await typeInto(tester, field, 'Grace');
    await tap(tester, find.text('OK'));
    expect(answers.last, (
      accept: true,
      text: 'Grace',
      silence: false,
      taken: false,
    ));
  });

  testWidgets('a dialog takes the keyboard only from its own page', (
    tester,
  ) async {
    await show(tester);
    beside.requestFocus();
    ask(.prompt);
    await tester.pumpAndSettle();
    expect(beside.hasPrimaryFocus, isTrue);
    await key(tester, .enter);
    await key(tester, .escape);
    expect(answers, isEmpty);
    await tap(tester, find.text('Cancel'));
    expect(beside.hasPrimaryFocus, isTrue);
    final focuses = engine.focuses;

    ask(.confirm, focused: true);
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(answers.last.accept, isTrue);
    expect(engine.focuses, focuses + 1);

    ask(.prompt, filled: 'Ada', focused: true);
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(answers.last, (
      accept: true,
      text: 'Ada',
      silence: false,
      taken: false,
    ));

    ask(.confirm, focused: true);
    await tester.pumpAndSettle();
    await key(tester, .escape);
    expect(answers.last.accept, isFalse);

    ask(.confirm, focused: true);
    await tester.pumpAndSettle();
    await key(tester, .tab);
    await key(tester, .enter);
    expect(answers.last.accept, isFalse, reason: 'Cancel had the focus');
  });

  testWidgets('the question about an unencrypted website is only answered with '
      'yes on its own button', (tester) async {
    await show(tester);
    void question() => ask(
      .unencrypted,
      host: 'a.example',
      title: 'a.example is not encrypted',
      action: 'Load anyway',
      focused: true,
    );
    for (final press in [LogicalKeyboardKey.enter, LogicalKeyboardKey.escape]) {
      question();
      await tester.pumpAndSettle();
      expectOne(find.text('a.example is not encrypted'));
      await key(tester, press);
      expect(answers.last.accept, isFalse);
    }
    question();
    await tester.pumpAndSettle();
    await tap(tester, find.text('Cancel'));
    expect(answers.last.accept, isFalse);
    question();
    await tester.pumpAndSettle();
    await tap(tester, find.text('Load anyway'));
    expect(answers.last.accept, isTrue);
    expect(answers, hasLength(4));
  });

  testWidgets('a page that asks again can be silenced', (tester) async {
    await show(tester);
    ask(.alert, again: true);
    await tester.pumpAndSettle();
    final silence = find.bySemanticsLabel('Don’t let this page ask again');
    expect(
      tester.getSemantics(silence),
      isSemantics(
        label: 'Don’t let this page ask again',
        hasCheckedState: true,
        isChecked: false,
        hasTapAction: true,
        hasEnabledState: true,
        isEnabled: true,
        isFocusable: true,
        hasFocusAction: true,
      ),
    );
    await tap(tester, find.text('Don’t let this page ask again'));
    expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isTrue);
    await tap(tester, find.text('OK'));
    expect(answers.single.silence, isTrue);
  });

  testWidgets('a dialog that moves keeps what was typed and chosen', (
    tester,
  ) async {
    await show(tester);
    final moved = ask(.prompt, filled: 'Ada', again: true);
    await tester.pumpAndSettle();
    await typeInto(tester, field, 'Grace');
    await tap(tester, find.text('Don’t let this page ask again'));
    moved.answer(accept: false, taken: true);
    await tester.pumpAndSettle();
    expectNone(field);
    expect(answers.single, (
      accept: false,
      text: 'Grace',
      silence: true,
      taken: true,
    ));
    engine.ask(
      BrowserDialog(
        kind: .prompt,
        host: 'shop.dev',
        text: 'Name',
        filled: 'Grace',
        again: true,
        silence: true,
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(field).controller!.text, 'Grace');
    expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isTrue);
  });

  testWidgets('a long dialog keeps its answers in reach and the end of its '
      'host in sight, also while the page floats', (tester) async {
    for (final floating in [false, true]) {
      await show(tester, floating: floating);
      ask(
        .prompt,
        host: 'http://${'a.' * 60}evil.dev:8080',
        text: List.filled(20, 'All your files').join('\n'),
        again: true,
      );
      await tester.pumpAndSettle();
      expectOne(find.textContaining(RegExp(r'^http://….*:8080$')));
      final ok = find.text('OK');
      await tester.ensureVisible(ok);
      await tap(tester, ok);
      expect(answers, hasLength(1));
      await tester.pumpWidget(const SizedBox());
      page.dispose();
    }
  });

  test('a dialog ends with its page and gives way to the next one', () async {
    answers = [];
    page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    ask(.confirm);
    final next = ask(.confirm);
    await pumpEventQueue();
    expect(answers, hasLength(1));
    expect(page.dialog, same(next));
    page.dispose();
    await pumpEventQueue();
    expect(answers.map((answer) => answer.accept), [false, false]);
  });
}
