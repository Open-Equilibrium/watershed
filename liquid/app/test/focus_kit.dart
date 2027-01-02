import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

List<String> heardAnnouncements() {
  final heard = <String>[];
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  messenger.setMockMessageHandler('flutter/accessibility', (message) async {
    final event =
        const StandardMessageCodec().decodeMessage(message)!
            as Map<Object?, Object?>;
    if (event['type'] == 'announce') {
      heard.add(
        (event['data']! as Map<Object?, Object?>)['message']! as String,
      );
    }
    return null;
  });
  addTearDown(
    () => messenger.setMockMessageHandler('flutter/accessibility', null),
  );
  return heard;
}

Future<void> undo(WidgetTester tester) => chord(tester, .metaLeft, .keyZ);

Future<void> tabTo(WidgetTester tester, Finder target) async {
  final inside = find.descendant(
    of: target,
    matching: find.byType(Focus),
    matchRoot: true,
  );
  for (var press = 0; press < 80; press++) {
    final focus = FocusManager.instance.primaryFocus?.context;
    if (focus != null && inside.evaluate().contains(focus)) return;
    await tester.sendKeyEvent(.tab);
    await tester.pumpAndSettle();
  }
  fail('Tab never reached $target');
}

Future<void> repeatOn(WidgetTester tester, Finder button) async {
  for (final key in [
    LogicalKeyboardKey.enter,
    LogicalKeyboardKey.numpadEnter,
    LogicalKeyboardKey.space,
    LogicalKeyboardKey.select,
    LogicalKeyboardKey.gameButtonA,
  ]) {
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(key);
    await tabTo(tester, button);
    await tester.sendKeyRepeatEvent(key);
    await tester.sendKeyUpEvent(key);
    await tester.pumpAndSettle();
  }
}

Future<void> _pass(
  bool Function() came,
  Duration longest, [
  Future<void> Function()? between,
]) async {
  final waited = Stopwatch()..start();
  while (!came() && waited.elapsed < longest) {
    await Future<void>.delayed(const Duration(milliseconds: 5));
    await between?.call();
  }
}

Future<void> answer(
  WidgetTester tester,
  String what,
  bool Function() came, {
  bool render = true,
}) async {
  await tester.runAsync(
    () => _pass(
      came,
      const Duration(minutes: 1),
      render ? tester.pump : tester.idle,
    ),
  );
  expect(came(), isTrue, reason: '$what did not come within a minute');
}

Future<void> answerOutside(String what, bool Function() came) async {
  await _pass(came, const Duration(seconds: 20));
  expect(came(), isTrue, reason: '$what did not come within 20 seconds');
}

void runIdleTasksDuringAnimations(WidgetTester tester) {
  final strategy = tester.binding.schedulingStrategy;
  tester.binding.schedulingStrategy = ({
    required priority,
    required scheduler,
  }) => true;
  addTearDown(() => tester.binding.schedulingStrategy = strategy);
}

Future<void> press(
  WidgetTester tester,
  Finder finder, {
  int buttons = kPrimaryButton,
}) async {
  final card = find.ancestor(
    of: finder,
    matching: find.byType(FocusableButtons),
  );
  if (card.evaluate().isNotEmpty) await tester.pump(answerStands);
  await tester.tap(finder, buttons: buttons);
}

Future<void> hoverTap(WidgetTester tester, Finder finder) async {
  final mouse = await tester.createGesture(kind: .mouse);
  await mouse.addPointer(location: tester.getCenter(finder));
  await tester.pump();
  await mouse.down(tester.getCenter(finder));
  await mouse.up();
  await mouse.removePointer();
  await tester.pumpAndSettle();
}

Future<void> tap(
  WidgetTester tester,
  Finder finder, {
  int buttons = kPrimaryButton,
}) async {
  await press(tester, finder, buttons: buttons);
  await tester.pumpAndSettle();
}

Future<void> pressTold(WidgetTester tester, Pattern label) async {
  tester.semantics.tap(find.semantics.byLabel(label));
  await tester.pumpAndSettle();
}

Future<void> tapAt(WidgetTester tester, Offset at) async {
  await tester.tapAt(at);
  await tester.pumpAndSettle();
}

Future<void> submitField(WidgetTester tester) async {
  await tester.testTextInput.receiveAction(.done);
  await tester.pumpAndSettle();
}

Future<void> key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

Future<void> chord(
  WidgetTester tester,
  LogicalKeyboardKey held,
  LogicalKeyboardKey key,
) async {
  await tester.sendKeyDownEvent(held);
  await tester.sendKeyEvent(key);
  await tester.sendKeyUpEvent(held);
  await tester.pumpAndSettle();
}

Finder _lineFieldIn(Finder field) =>
    find.descendant(of: field, matching: find.byType(LineField));

({TextEditingController controller, FocusNode focus, String? hint}) textIn(
  WidgetTester tester,
  Finder field,
) {
  final lines = _lineFieldIn(field);
  if (lines.evaluate().isNotEmpty) {
    final LineField(:controller, :focusNode, :hint) = tester.widget(lines);
    return (controller: controller, focus: focusNode, hint: hint);
  }
  final editable = tester.widget<EditableText>(
    find.descendant(of: field, matching: find.byType(EditableText)),
  );
  return (
    controller: editable.controller,
    focus: editable.focusNode,
    hint: tester.widget<TextField>(field).decoration?.hintText,
  );
}

Future<void> writeIn(WidgetTester tester, Finder field, String text) async {
  if (_lineFieldIn(field).evaluate().isEmpty) {
    return tester.enterText(field, text);
  }
  textIn(tester, field).focus.requestFocus();
  await tester.pump();
  tester.testTextInput.enterText(text);
  await tester.idle();
}

Future<void> typeInto(WidgetTester tester, Finder field, String text) async {
  await writeIn(tester, field, text);
  await tester.pumpAndSettle();
}

LineFieldState linesIn(WidgetTester tester, Finder at) => tester.state(
  find.descendant(of: at, matching: find.byType(LineField), matchRoot: true),
);

TextEditingController codeIn(WidgetTester tester, Finder at) =>
    linesIn(tester, at).widget.controller;

Future<void> enterCode(WidgetTester tester, Finder at, String text) async {
  linesIn(tester, at).widget.focusNode.requestFocus();
  await tester.pump();
  tester.testTextInput.enterText(text);
  await tester.pump();
}

Future<String?> copied(
  WidgetTester tester,
  Future<void> Function() copy,
) async {
  String? text;
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData') {
      text = (call.arguments as Map)['text'] as String?;
    }
    return null;
  });
  addTearDown(
    () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
  );
  await copy();
  await tester.pumpAndSettle();
  return text;
}

List<String> askedOfSystem() {
  final asked = <String>[];
  final system = Links.system;
  Links.system = (method, url) async => asked.add('$method $url');
  addTearDown(() => Links.system = system);
  return asked;
}

Finder inside(Finder outer, Finder inner) =>
    find.descendant(of: outer, matching: inner);

Finder mentioning(List<String> facts) => find.textContaining(
  RegExp(facts.map(RegExp.escape).join('.*'), dotAll: true),
);

void expectOne(Finder finder) => expect(finder, findsOneWidget);

void expectNone(Finder finder) => expect(finder, findsNothing);

Future<void> pumpApp(
  WidgetTester tester,
  Widget home, {
  Size? size,
  bool motion = false,
}) async {
  if (size != null) await tester.binding.setSurfaceSize(size);
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: !motion),
        child: child ?? const SizedBox.shrink(),
      ),
      home: home,
    ),
  );
  await tester.pumpAndSettle();
}

String semanticsText(SemanticsNode node) {
  final text = StringBuffer()
    ..write(node.label)
    ..write(node.value)
    ..write(node.hint)
    ..write(node.tooltip);
  node.visitChildren((child) {
    text.write(semanticsText(child));
    return true;
  });
  return text.toString();
}

Future<void> typeAtLine(
  WidgetTester tester,
  Finder at,
  int line,
  String typed,
) async {
  final field = linesIn(tester, at);
  final start = field.lines.startOf(line);
  field.widget.focusNode.requestFocus();
  field.widget.controller.selection = .collapsed(offset: start);
  field.reveal(.collapsed(start));
  await tester.pumpAndSettle();
  final known = TextEditingValue.fromJSON(tester.testTextInput.editingState!);
  tester.testTextInput.updateEditingValue(
    known.replaced(known.selection, typed),
  );
  await tester.pumpAndSettle();
  expect(field.lines.shown(line), startsWith(typed));
}

Future<void> confirmComposed(
  WidgetTester tester,
  Finder field,
  String text,
) async {
  textIn(tester, field).focus.requestFocus();
  await tester.pump();
  final typed = TextEditingValue(
    text: text,
    selection: .collapsed(offset: text.length),
    composing: TextRange(start: 0, end: text.length),
  );
  tester.testTextInput.updateEditingValue(typed);
  await tester.pumpAndSettle();
  await key(tester, .enter);
  expect(textIn(tester, field).controller.text, text);
  tester.testTextInput.updateEditingValue(typed.copyWith(composing: .empty));
  await tester.pumpAndSettle();
}
