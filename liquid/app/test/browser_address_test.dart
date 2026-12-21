import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_address.dart';

void main() {
  test('the relay recognizes loopback aliases without taking other hosts', () {
    for (final host in [
      'app.localhost',
      '127.1',
      '0177.0.0.1',
      '0x7f000001',
      '0.0.0.0',
      '[::1]',
      '[::]',
      '[::ffff:127.0.0.1]',
    ]) {
      expect(
        browserIsLoopback(Uri.parse('http://$host:3000')),
        isTrue,
        reason: host,
      );
    }
    for (final host in [
      'localhost.example.com',
      '127.0.0.1.example.com',
      '128.0.0.1',
      '[2001:db8::1]',
      '[::ffff:192.0.2.1]',
    ]) {
      expect(
        browserIsLoopback(Uri.parse('http://$host:3000')),
        isFalse,
        reason: host,
      );
    }
  });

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
}
