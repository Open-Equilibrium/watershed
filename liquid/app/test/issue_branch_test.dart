import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/issue_branch.dart';

void main() {
  test('a tracker key such as ENG-97 is lowercased before the title', () {
    expect(
      issueBranch('ENG-97', 'Fix: the login (again)!', const {}),
      'eng-97-fix-the-login-again',
    );
  });

  test('an issue branch keeps to 60 characters and ends on a word', () {
    final name = issueBranch(
      '#1234',
      'Exporting very large spreadsheets times out on slow connections',
      const {},
    );
    expect(name.length, lessThanOrEqualTo(60));
    expect(name, startsWith('1234-exporting-very-large-spreadsheets'));
    expect(name, isNot(endsWith('-')));
  });

  test('a taken branch name tries numbers until one is free', () {
    expect(
      issueBranch('#97', 'CSV export', const {
        '97-csv-export',
        '97-csv-export-2',
      }),
      '97-csv-export-3',
    );
  });
}
