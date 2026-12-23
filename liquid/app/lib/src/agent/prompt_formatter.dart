import 'package:flutter/services.dart';

import '../pasted_keys/key_pastes.dart';
import 'citation_text.dart';

class PromptFormatter({required super.onKeys, required super.fillSecret})
    extends KeyFormatter {
  @override
  TextEditingValue settled(TextEditingValue before, TextEditingValue next) =>
      withWholeTokens(before, next);
}
