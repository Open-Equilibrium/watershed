import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_address_text.dart';

void main() {
  testWidgets('a narrow place shortens a host at its front', (tester) async {
    await tester.pumpWidget(
      const Directionality(
        textDirection: .ltr,
        child: Center(
          child: SizedBox(
            width: 200,
            child: BrowserAddressText('accounts.bank.example.evil.dev'),
          ),
        ),
      ),
    );
    expect(tester.widget<Text>(find.byType(Text)).data, startsWith('…'));
  });

  test('an address drops what stands before its host', () {
    expect(
      shortAddress('https://bank.example@evil.dev/x', (_) => true),
      'https://evil.dev/x',
    );
  });
}
