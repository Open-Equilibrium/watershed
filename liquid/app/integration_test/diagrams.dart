import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/diagram_picture.dart';

String diagram(String fence, int number) =>
    """

```$fence
flowchart LR
  A[Reader $number] -->|lines| B(Parser)
  B --> C{Known?}
  C -->|yes| D[(Store)]
  C -->|no| E((Report))
  D --> F[Caller $number]
  E --> F
```
""";

Iterable<String> drawnDiagrams() => [
  for (final picture in find.byType(DiagramPicture).evaluate())
    if (find
        .descendant(
          of: find.byWidget(picture.widget),
          matching: find.byType(Image),
        )
        .evaluate()
        .isNotEmpty)
      (picture.widget as DiagramPicture).source,
];
