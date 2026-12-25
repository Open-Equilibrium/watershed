import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_address.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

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

  test('an address on a near network goes to HTTP by its literal only', () {
    for (final host in [
      '10.1.2.3',
      '172.16.0.1',
      '172.31.9.9',
      '192.168.1.20',
      '169.254.3.4',
      '100.64.0.1',
      '3232235777',
      '0300.0250.1.1',
      '[::ffff:192.168.1.1]',
      '[fd7a:115c:a1e0::1]',
      '[fe80::1]',
      'nas.local',
      'NAS.LOCAL.',
      'box.tail1234.ts.net:8080',
      'example.com@192.168.1.1',
    ]) {
      expect(browserIsNearby(.parse('https://$host/')), isTrue, reason: host);
    }
    for (final host in [
      'example.com',
      '172.32.0.1',
      '100.128.0.1',
      '11.0.0.1',
      '[2001:db8::1]',
      '[::ffff:8.8.8.8]',
      '192.168.1.1.example.com',
      'box.tail1234.ts.net',
      'box.tail1234.ts.net:443',
      'ts.net:8080',
      'evilts.net:8080',
      '192.168.1.1@example.com',
    ]) {
      expect(browserIsNearby(.parse('https://$host/')), isFalse, reason: host);
    }
  });

  test('only an address typed without a scheme leaves HTTPS open', () {
    bool guessed(String text) =>
        browserGuessedScheme(text, browserAddressOf(text)!);
    for (final text in [
      'example.com',
      ' example.com:8080/a?b#c ',
      'example.com/a:443',
      'example.com:4430',
    ]) {
      expect(guessed(text), isTrue, reason: text);
    }
    for (final text in [
      'https://example.com',
      'http://example.com',
      'two words',
      'word',
      'localhost:3000',
      'example.com:443',
      'example.com:443/a',
      '192.168.1.1:443',
      'nas.local:0443?a',
    ]) {
      expect(guessed(text), isFalse, reason: text);
    }
  });

  test('a page with a scheme other than http or https is refused', () {
    expect(
      () => browserAddressOf('javascript:alert(1)'),
      throwsFormatException,
    );
    expect(() => browserAddressOf('file:///etc/hosts'), throwsFormatException);
  });

  test('words go to the chosen search engine, a custom one only where its '
      'address keeps the host fixed', () {
    expect(
      browserAddressOf('two words'),
      Uri.parse('https://duckduckgo.com/?q=two%20words'),
    );
    const kagi = BrowserDefaults(search: .kagi);
    expect(
      browserAddressOf('a&b', search: kagi.searchTemplate),
      Uri.parse('https://kagi.com/search?q=a%26b'),
    );
    String custom(String template) =>
        BrowserDefaults(search: .custom, customSearch: template).searchTemplate;
    const own = 'https://find.example/%s?l=en';
    expect(custom(own), own);
    for (final unusable in [
      '',
      'https://find.example/',
      'ftp://find.example/%s',
      'https://%s.example/',
      'https://%s@find.example/',
    ]) {
      expect(custom(unusable), duckDuckGoSearch, reason: unusable);
    }
  });

  test('saved browser defaults survive, and unusable values fall back', () {
    final saved = BrowserDefaults(
      viewport: (
        width: 375,
        height: 667,
        preset: devicePresets.first,
        aspectRatio: null,
      ),
      zoom: 1.25,
      search: .custom,
      customSearch: 'https://find.example/%s',
      openLinksInApp: true,
    );
    final read = BrowserDefaults.fromJson(jsonDecode(jsonEncode(saved)));
    expect(read.viewport, saved.viewport);
    expect(read.viewport?.preset?.label, 'iPhone SE');
    expect(read.zoom, 1.25);
    expect(read.searchTemplate, 'https://find.example/%s');
    expect(read.openLinksInApp, isTrue);

    final broken = BrowserDefaults.fromJson({
      'viewport': {'width': 10, 'height': 667},
      'zoom': 1.234,
      'search': 'altavista',
    });
    expect(broken.viewport, isNull);
    expect(broken.zoom, 1);
    expect(broken.search, SearchEngine.duckduckgo);
    expect(broken.openLinksInApp, isFalse);
  });
}
