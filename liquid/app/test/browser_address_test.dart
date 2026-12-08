import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_address.dart';

void main() {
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
