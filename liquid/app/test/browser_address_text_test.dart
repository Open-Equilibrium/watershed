import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_address_text.dart';

void main() {
  String cut(String address, int most) =>
      shortAddress(address, (text) => text.length <= most);

  test('an address keeps the end of its host in sight', () {
    const long =
        'https://accounts.bank.example.aaaaaaaaaaaaaaaa.evil.dev/login';
    expect(cut(long, 200), long);
    expect(cut(long, 26), 'https://…aaaaaaaa.evil.dev');
    expect(cut('https://a.dev/a/long/path', 16), 'https://a.dev/a/long/path');
    expect(cut('accounts.bank.example.evil.dev:81', 12), '…evil.dev:81');
    expect(cut('https://bank.example@evil.dev/x', 99), 'https://evil.dev/x');
    expect(cut('about:blank', 99), 'about:blank');
    expect(cut('https://a.dev', 0), 'https://…');
  });

  testWidgets('a narrow place shortens a host at its front', (tester) async {
    await tester.pumpWidget(
      const Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox(
            width: 200,
            child: BrowserAddressText('accounts.bank.example.evil.dev'),
          ),
        ),
      ),
    );
    final shown = tester.widget<Text>(find.byType(Text)).data!;
    expect(shown, startsWith('…'));
    expect(shown, endsWith('.dev'));
  });
}
