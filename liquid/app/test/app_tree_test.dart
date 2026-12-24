import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/app_tree.dart';
import 'package:liquid/src/workspace/css/css_value.dart';

Json _heard(Json tree) => jsonDecode(jsonEncode(tree)) as Json;

void main() {
  test('a change shares every node it does not name', () {
    final tree = AppTree();
    Json text(String said) => {
      'type': 'p',
      'children': <Object?>[said],
    };
    final first = tree.take(
      _heard({
        'type': 'main',
        'children': <Object?>[text('a'), text('b'), text('c')],
        'css': {
          'styles': [1],
          'pictures': {'a': 1},
        },
        'sent': 1,
      }),
    );
    final next = tree.take(
      _heard({
        'since': 1,
        'sent': 2,
        'pictures': true,
        'css': {
          'styles': [2],
        },
        'root': {
          'type': 'main',
          'children': <Object?>[
            {
              'same': [1, 2],
            },
            {
              'type': 'p',
              'from': 0,
              'children': <Object?>['z'],
            },
          ],
        },
      }),
    );
    final [a, b, c] = first['children']! as List;
    final [d, e, f] = next['children']! as List;
    expect(
      [identical(b, d), identical(c, e), identical(a, f)],
      [true, true, false],
    );
    expect(f, text('z'));
    expect(next['css'], {
      'styles': [1, 2],
      'pictures': {'a': 1},
    });
    expect(() => tree.take({'since': 1, 'css': next['css']}), throwsStateError);
  });
}
