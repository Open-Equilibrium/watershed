import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_address.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

void main() {
  test(
    'an address counts as local by its loopback aliases, never by its name',
    () {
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
    },
  );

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
    );
    final read = BrowserDefaults.fromJson(jsonDecode(jsonEncode(saved)));
    expect(read.viewport, saved.viewport);
    expect(read.viewport?.preset?.label, 'iPhone SE');
    expect(read.zoom, 1.25);
    expect(read.searchTemplate, 'https://find.example/%s');

    final broken = BrowserDefaults.fromJson({
      'viewport': {'width': 10, 'height': 667},
      'zoom': 1.234,
      'search': 'altavista',
      'openLinksInApp': true,
      'profiles': {
        'own': [
          {'id': 'work', 'name': 'Work'},
        ],
        'plain': {
          'default': ['huts.example'],
        },
      },
    });
    expect(broken.viewport, isNull);
    expect(broken.zoom, 1);
    expect(broken.search, SearchEngine.duckduckgo);
    expect(broken.toJson().keys, [
      'zoom',
      'appearance',
      'search',
      'customSearch',
    ]);
  });
}
