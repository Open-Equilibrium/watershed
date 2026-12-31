import 'shortcuts/keymap.dart' show shownKeys;

class const SettingText(final String title, final String _description) {
  String get description => shownKeys(_description);
  String get resetLabel => 'Reset ${title.toLowerCase()} to default';
}
