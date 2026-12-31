final hiddenCharacters = RegExp(
  r'[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\u2800]',
  unicode: true,
);

String escapeHidden(String text) => text.replaceAllMapped(
  hiddenCharacters,
  (match) =>
      '<U+${match[0]!.runes.first.toRadixString(16).toUpperCase().padLeft(4, '0')}>',
);

String spelledOut(String text) => text
    .replaceAll('<U+', '<U+003C>U+')
    .split('\n')
    .map(escapeHidden)
    .join('\n');
