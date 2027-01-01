import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/issue_branch.dart';

void main() {
  test('a tracker key such as ENG-97 is lowercased before the title', () {
    expect(
      issueBranch('ENG-97', 'Fix: the login (again)!', const {}),
      'eng-97-fix-the-login-again',
    );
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
