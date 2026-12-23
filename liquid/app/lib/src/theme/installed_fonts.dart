import 'package:flutter/services.dart';

import 'look.dart' show fontFamilyMax;

abstract final class InstalledFonts() {
  static const channel = MethodChannel('liquid/fonts');

  static Future<List<String>?> families() async {
    try {
      final found = await channel.invokeListMethod<String>('families');
      final families = {
        for (final family in found ?? const <String>[])
          if (family.isNotEmpty &&
              !family.startsWith('.') &&
              family.length <= fontFamilyMax)
            family,
      }.toList();
      if (families.isEmpty) return null;
      return families
        ..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
    } on MissingPluginException {
      return null;
    } on PlatformException {
      return null;
    }
  }
}
