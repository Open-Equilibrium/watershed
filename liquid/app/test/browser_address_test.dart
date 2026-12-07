import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_address.dart';

void main() {
  test(
    'an address bar entry is a page as T3 Code reads it: localhost and a '
    'port over http, a host over https, and anything with spaces a search',
    () {
      expect(
        browserAddressOf('localhost:5173').toString(),
        'http://localhost:5173',
      );
      expect(
        browserAddressOf('127.0.0.1:8080/app').toString(),
        'http://127.0.0.1:8080/app',
      );
      expect(
        browserAddressOf('example.com/docs').toString(),
        'https://example.com/docs',
      );
      expect(
        browserAddressOf('flutter dev server').toString(),
        'https://duckduckgo.com/?q=flutter+dev+server',
      );
      expect(browserAddressOf('   '), isNull);
    },
  );

  test('a page with a scheme other than http or https is refused', () {
    expect(
      () => browserAddressOf('javascript:alert(1)'),
      throwsFormatException,
    );
    expect(() => browserAddressOf('file:///etc/hosts'), throwsFormatException);
  });

  test('the browser may show only web pages and about:blank', () {
    expect(browserMayShow(Uri.parse('https://example.com')), isTrue);
    expect(browserMayShow(Uri.parse('http://localhost:5173')), isTrue);
    expect(browserMayShow(Uri.parse('about:blank')), isTrue);
    expect(browserMayShow(Uri.parse('file:///etc/hosts')), isFalse);
    expect(browserMayShow(Uri.parse('mailto:a@example.com')), isFalse);
  });

  test(
    'every loopback spelling counts as this Mac, and other hosts do not',
    () {
      for (final host in [
        'http://localhost:3000',
        'http://app.localhost:3000',
        'http://127.0.0.2:3000',
        'http://127.1:3000',
        'http://2130706433:3000',
        'http://[::1]:3000',
        'http://[::ffff:127.0.0.1]:3000',
        'http://0.0.0.0:3000',
        'http://[::]:3000',
      ]) {
        expect(browserIsLoopback(Uri.parse(host)), isTrue, reason: host);
      }
      for (final host in [
        'https://example.com',
        'http://10.0.0.5:3000',
        'http://128.0.0.1:3000',
        'http://[::ffff:10.0.0.1]:3000',
      ]) {
        expect(browserIsLoopback(Uri.parse(host)), isFalse, reason: host);
      }
    },
  );
}
