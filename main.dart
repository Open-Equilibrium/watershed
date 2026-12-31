import 'package:flutter/widgets.dart';

void main() => runApp(
  const ColoredBox(
    color: Color(0xffffffff),
    child: Center(
      child: SizedBox.square(
        dimension: 440,
        child: DecoratedBox(
          decoration: BoxDecoration(color: Color(0xff0055cc), shape: BoxShape.circle),
        ),
      ),
    ),
  ),
);
