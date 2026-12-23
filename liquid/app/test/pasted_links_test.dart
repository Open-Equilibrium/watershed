import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/rich_text/pasted_links.dart';

void main() {
  test('keeps repeated labels with distinct destinations', () {
    expect(
      withPastedLinks(
        "Guide: Guide, Guide.",
        "<p>Guide: <a href=\"https://example.com/start\">Guide</a>, <a href=\"https://example.com/end\">Guide</a>.</p>",
      ),
      "Guide: [Guide](https://example.com/start), [Guide](https://example.com/end).",
    );
  });
  test('keeps nested labels, punctuation and native clipboard line breaks', () {
    expect(
      withPastedLinks(
        "First line\n\nRead [the guide] & notes",
        "<p>First line</p><p>Read <a href=\"https://example.com/guide(part)?a=1&amp;b=2\"><strong>[the guide]</strong></a> &amp; notes</p>",
      ),
      "First line\n\nRead [\\[the guide\\]](https://example.com/guide\\(part\\)?a=1&amp;b=2) & notes",
    );
  });
  test('keeps linked identifiers inside code samples as code', () {
    expect(
      withPastedLinks(
        "pub fn new(v: Vec<u8>) -> Self",
        "<pre><code>pub fn new(v: <a href=\"https://doc.rust-lang.org/std/vec/struct.Vec.html\">Vec</a>&lt;<a href=\"https://doc.rust-lang.org/std/primitive.u8.html\">u8</a>&gt;) -&gt; Self</code></pre>",
      ),
      "pub fn new(v: Vec<u8>) -> Self",
    );
  });
  test('keeps mailto links whose address has spaces', () {
    expect(
      withPastedLinks(
        "Email Jane today",
        "<p><a href=\"mailto:Jane Doe &lt;jane@example.com&gt;\">Email Jane</a> today</p>",
      ),
      "[Email Jane](mailto:Jane%20Doe%20<jane@example.com>) today",
    );
  });
  test('keeps query-like text outside a pasted link', () {
    expect(
      withPastedLinks(
        "See https://example.com/api/?view=full",
        "<p>See <a href=\"https://example.com/api/\">https://example.com/api/</a>?view=full</p>",
      ),
      "See [https://example.com/api/](https://example.com/api/)?view=full",
    );
  });
  test('keeps bare web addresses that URL normalization rewrites', () {
    expect(
      withPastedLinks(
        "See https://t3.codes, https://de.wikipedia.org/wiki/Straße, https://T3.CODES/docs, https://t3.codes:443/docs, http://t3.codes:80/docs, https://t3.codes?q=1, and https://t3.codes#top.",
        "<p>See <a href=\"https://t3.codes/\">https://t3.codes</a>, <a href=\"https://de.wikipedia.org/wiki/Stra%C3%9Fe\">https://de.wikipedia.org/wiki/Straße</a>, <a href=\"https://t3.codes/docs\">https://T3.CODES/docs</a>, <a href=\"https://t3.codes/docs\">https://t3.codes:443/docs</a>, <a href=\"http://t3.codes/docs\">http://t3.codes:80/docs</a>, <a href=\"https://t3.codes/?q=1\">https://t3.codes?q=1</a>, and <a href=\"https://t3.codes/#top\">https://t3.codes#top</a>.</p>",
      ),
      "See https://t3.codes, https://de.wikipedia.org/wiki/Straße, https://T3.CODES/docs, https://t3.codes:443/docs, http://t3.codes:80/docs, https://t3.codes?q=1, and https://t3.codes#top.",
    );
  });
  test(
    'keeps links inside a numbered list whose plain text writes the numbers',
    () {
      expect(
        withPastedLinks(
          "1. Docs\n2. Site",
          "<ol><li><a href=\"https://example.com/docs\">Docs</a></li><li><a href=\"https://example.com/site\">Site</a></li></ol>",
        ),
        "1. [Docs](https://example.com/docs)\n2. [Site](https://example.com/site)",
      );
    },
  );
  test('keeps links inside a bulleted list whose plain text writes the bullets', () {
    expect(
      withPastedLinks(
        "• Docs\n• Site",
        "<ul><li><a href=\"https://example.com/docs\">Docs</a></li><li><a href=\"https://example.com/site\">Site</a></li></ul>",
      ),
      "• [Docs](https://example.com/docs)\n• [Site](https://example.com/site)",
    );
  });
}
