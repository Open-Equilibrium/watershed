import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/theme/theme.dart';

const lineStyle = TextStyle(
  fontFamily: 'FlutterTest',
  fontSize: 10,
  height: 2,
  letterSpacing: 0,
);

LineFieldState lineField(WidgetTester tester) =>
    tester.state(find.byType(LineField));

Widget lineApp(
  Widget field, {
  Size size = const Size(200, 100),
  Brightness brightness = Brightness.light,
}) => MaterialApp(
  theme: liquidTheme(brightness),
  themeAnimationDuration: Duration.zero,
  home: Scaffold(
    body: Align(
      alignment: Alignment.topLeft,
      child: SizedBox.fromSize(size: size, child: field),
    ),
  ),
);

class LineKit {
  LineKit(String text) : text = TextEditingController(text: text) {
    final first = this.text;
    addTearDown(first.dispose);
    addTearDown(focus.dispose);
  }

  TextEditingController text;
  final focus = FocusNode();

  LineField field({
    bool wrap = true,
    bool readOnly = false,
    int? window = 4000,
    LineHeight height = LineHeight.fill,
    Widget? Function(BuildContext, int)? row,
  }) => LineField(
    controller: text,
    focusNode: focus,
    style: lineStyle,
    height: height,
    wrap: wrap,
    readOnly: readOnly,
    inputWindow: window,
    row: row,
  );

  void swap(TextEditingValue value) {
    final next = TextEditingController.fromValue(value);
    addTearDown(next.dispose);
    text = next;
  }

  Future<void> show(WidgetTester tester, Widget app) async {
    await tester.pumpWidget(app);
    focus.requestFocus();
    await tester.pump();
    await tester.pump();
  }
}
