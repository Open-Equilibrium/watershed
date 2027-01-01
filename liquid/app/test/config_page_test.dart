import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/file_comparison.dart';
import 'package:liquid/src/theme/theme.dart';

void main() {
  testWidgets('a replacement preserves page boundaries and the final line', (
    tester,
  ) async {
    final common = List.generate(99, (i) => 'example $i\n').join();
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: SingleChildScrollView(
            child: FileComparison(
              name: 'SKILL.md',
              before: '${common}end \n',
              after: '${common}end',
              left: 'Current',
              right: 'Proposed',
              fullText: false,
            ),
          ),
        ),
      ),
    );
    expect(find.text('1–100 of 101'), findsOneWidget);
    expect(find.text('end ', findRichText: true), findsOneWidget);
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('101–101 of 101'), findsOneWidget);
    expect(find.text('end', findRichText: true), findsOneWidget);
    expect(find.text('No final newline'), findsOneWidget);
    await tester.tap(find.text('Previous'));
    await tester.pumpAndSettle();
    expect(find.text('end ', findRichText: true), findsOneWidget);
  });
}
