enum ValueSection { env, headers }

const _sections = {'env': ValueSection.env, 'headers': ValueSection.headers};

class ValueSlot {
  const ValueSlot({
    required this.section,
    required this.key,
    required this.keyStart,
    required this.start,
    required this.end,
  });

  final ValueSection section;
  final String key;
  final int keyStart;
  final int start;
  final int end;
}

class _Frame {
  _Frame({required this.object, this.section});

  final bool object;
  final ValueSection? section;
  String key = '';
  int keyStart = -1;
  bool afterColon = false;
}

bool isJsonSpace(String char) => char == ' ' || char == '\t' || char == '\r';

bool _stops(String char) => isJsonSpace(char) || '\n{}[]:,"'.contains(char);

int _stringEnd(String text, int at) {
  var end = at + 1;
  while (end < text.length) {
    final char = text[end];
    if (char == '\n') return end;
    end += char == '\\' ? 2 : 1;
    if (char == '"') return end;
  }
  return text.length;
}

int _wordEnd(String text, int at) {
  var end = at + 1;
  while (end < text.length && !_stops(text[end])) {
    end++;
  }
  return end;
}

int _nestedEnd(String text, int at) {
  var depth = 0;
  var end = at;
  while (end < text.length) {
    final char = text[end];
    if (char == '"') {
      end = _stringEnd(text, end);
      continue;
    }
    if (char == '{' || char == '[') depth++;
    if (char == '}' || char == ']') depth--;
    end++;
    if (depth == 0) return end;
  }
  final line = text.indexOf('\n', at);
  return line < 0 ? text.length : line;
}

int jsonEnd(String text, int at) => switch (text[at]) {
  '{' || '[' => _nestedEnd(text, at),
  '"' => _stringEnd(text, at),
  _ => _wordEnd(text, at),
};

List<ValueSlot> valueSlots(String text) {
  final slots = <ValueSlot>[];
  final stack = <_Frame>[];
  var at = 0;
  while (at < text.length) {
    final char = text[at];
    if (isJsonSpace(char) || char == '\n') {
      at++;
      continue;
    }
    final frame = stack.lastOrNull;
    final value = frame != null && frame.object && frame.afterColon;
    if (value && frame.section != null && !'}]:,'.contains(char)) {
      final end = jsonEnd(text, at);
      slots.add(
        ValueSlot(
          section: frame.section!,
          key: frame.key,
          keyStart: frame.keyStart < 0 ? at : frame.keyStart,
          start: at,
          end: end,
        ),
      );
      at = end;
      continue;
    }
    switch (char) {
      case '{' || '[':
        stack.add(
          _Frame(
            object: char == '{',
            section: char == '{' && value && stack.length == 1
                ? _sections[frame.key]
                : null,
          ),
        );
        at++;
      case '}' || ']':
        if (stack.isNotEmpty) stack.removeLast();
        stack.lastOrNull?.afterColon = false;
        at++;
      case ':':
        frame?.afterColon = true;
        at++;
      case ',':
        frame
          ?..afterColon = false
          ..key = ''
          ..keyStart = -1;
        at++;
      case '"':
        final end = _stringEnd(text, at);
        if (frame != null && frame.object && !frame.afterColon) {
          frame
            ..key = text
                .substring(
                  at + 1,
                  end - (end - 1 > at && text[end - 1] == '"' ? 1 : 0),
                )
                .replaceAll(r'\"', '"')
            ..keyStart = at;
        }
        at = end;
      default:
        at = _wordEnd(text, at);
    }
  }
  return slots;
}
