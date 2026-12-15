import 'package:flutter/widgets.dart';

import '../text.dart';

typedef DraftKey = ({String? environment, String? thread, bool newAgent});

const DraftKey startDraft = (environment: null, thread: null, newAgent: false);
const DraftKey newAgentDraft = (
  environment: null,
  thread: null,
  newAgent: true,
);

class ComposerDrafts extends ChangeNotifier {
  var _composer = TextEditingController();
  final _stored = <DraftKey, TextEditingValue>{};
  var _key = startDraft;

  TextEditingController get composer => _composer;

  DraftKey get key => _key;

  void moveTo(DraftKey next) {
    if (next == _key) return;
    _keep(_key, _composer.value);
    _key = next;
    _composer = adoptController(
      _composer,
      create: (_) => TextEditingController.fromValue(
        _stored.remove(next) ?? TextEditingValue.empty,
      ),
    );
    notifyListeners();
  }

  void merge(DraftKey target, String draft) {
    if (target == _key) {
      _write(_merged(_composer.value, draft));
    } else {
      _keep(target, _merged(_stored[target] ?? TextEditingValue.empty, draft));
    }
  }

  void write(TextEditingValue value) => _write(value);

  VoidCallback takeSent() {
    final target = _key;
    final sent = _composer.text;
    _write(TextEditingValue.empty);
    return () => merge(target, sent);
  }

  void _keep(DraftKey target, TextEditingValue value) {
    if (value.text.isEmpty) {
      _stored.remove(target);
    } else {
      _stored[target] = value;
    }
  }

  void _write(TextEditingValue value) {
    if (!writeText(_composer, value)) return;
    _composer = adoptController(_composer);
    notifyListeners();
  }

  TextEditingValue _merged(TextEditingValue typed, String draft) {
    final bare = typed.text.trim();
    final text = bare.isEmpty
        ? draft
        : bare == draft.trim()
        ? typed.text
        : '$draft\n\n${typed.text}';
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }
}
