import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/issue_branch.dart';

void main() {
  test('an issue branch is its number and title, as GitHub names it', () {
    expect(
      issueBranch('#97', 'CSV export breaks on commas', const {}),
      '97-csv-export-breaks-on-commas',
    );
  });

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

  test('an existing branch name gets -2, then -3, within 60 characters', () {
    expect(
      issueBranch('#97', 'CSV export breaks on commas', const {
        '97-csv-export-breaks-on-commas',
      }),
      '97-csv-export-breaks-on-commas-2',
    );
    expect(
      issueBranch('#97', 'CSV export breaks on commas', const {
        '97-csv-export-breaks-on-commas',
        '97-csv-export-breaks-on-commas-2',
      }),
      '97-csv-export-breaks-on-commas-3',
    );
    final long = issueBranch(
      '#1234',
      'Exporting very large spreadsheets times out on slow connections',
      const {},
    );
    final next = issueBranch(
      '#1234',
      'Exporting very large spreadsheets times out on slow connections',
      {long},
    );
    expect(next, endsWith('-2'));
    expect(next.length, lessThanOrEqualTo(60));
  });
}
