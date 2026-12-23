import 'package:flutter/material.dart';

final _parts = RegExp(r'^([a-z][a-z\d+.-]*://)?([^/?#]*)(.*)$', dotAll: true);

String shortAddress(String address, bool Function(String text) fits) {
  final parts = _parts.firstMatch(address)!;
  final scheme = parts[1] ?? '';
  final host = parts[2]!.substring(parts[2]!.lastIndexOf('@') + 1);
  final rest = parts[3]!;
  if (host.isEmpty || fits('$scheme$host${rest.isEmpty ? '' : '…'}')) {
    return '$scheme$host$rest';
  }
  var (cut, all) = (1, host.length);
  while (cut < all) {
    final half = (cut + all) ~/ 2;
    fits('$scheme…${host.substring(half)}') ? all = half : cut = half + 1;
  }
  return '$scheme…${host.substring(cut)}';
}

class BrowserAddressText extends StatelessWidget {
  const BrowserAddressText(this.address, {super.key, this.style});

  final String address;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final painter = TextPainter(
        maxLines: 1,
        textDirection: TextDirection.ltr,
        textScaler: MediaQuery.textScalerOf(context),
      );
      final shown = DefaultTextStyle.of(context).style.merge(style);
      bool fits(String text) {
        painter
          ..text = TextSpan(text: text, style: shown)
          ..layout();
        return painter.width <= box.maxWidth;
      }

      final text = shortAddress(address, fits);
      painter.dispose();
      return Text(
        text,
        semanticsLabel: address,
        maxLines: 1,
        softWrap: false,
        overflow: TextOverflow.ellipsis,
        style: style,
      );
    },
  );
}
