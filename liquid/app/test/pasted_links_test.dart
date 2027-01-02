import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/pasted_html.dart';

void main() {
  test('named characters preserve web formatting', () {
    expect(pageMarkdown('<b>Caf&eacute; &mdash; &copy;</b>'), '**Café — ©**');
  });

  test('deleted web text keeps its strike mark', () {
    expect(
      pageMarkdown(
        '<s>a</s> <del>b</del> <strike>c</strike> '
        '<span style="text-decoration: line-through">d</span>',
      ),
      '~~a~~ ~~b~~ ~~c~~ ~~d~~',
    );
  });

  test('GitHub tasks, links and code keep Markdown structure', () {
    expect(
      pageMarkdown(
        '<ul><li><input type="checkbox" checked> Fix <code>x</code><ul><li>nested</li></ul></li>'
        '<li>See <a href="https://example.org/a">details</a></li></ul>'
        '<ol><li>Test</li></ol><pre><code>if (x &lt; 2) {}</code></pre>',
      ),
      '- [x] Fix `x`\n    - nested\n- See [details](https://example.org/a)\n1. Test\n\n```\nif (x < 2) {}\n```',
    );
  });

  test('only visible text and safe addresses reach Page Markdown', () {
    expect(
      pageMarkdown(
        '<style>hidden</style><!--not shown--><h1>A&#x200b;B</h1>'
        '<script>bad()</script><span style="display: none">secret</span>'
        '<img src="https://example.org/x"><a href="javascript:bad()">label</a>',
      ),
      '# AB\n\nlabel',
    );
    for (final html in [
      '<span>plain</span>',
      '<div style="font-family: Consolas; white-space: pre;">'
          '<span style="font-style: italic">  // hello</span></div>',
      '<p style="mso-list:l0">1. a</p>',
      '${'<div>' * 80}<b>x</b>',
      '<b>${'a' * 3000000}</b>',
    ]) {
      expect(pageMarkdown(html), isNull);
    }
  });

  for (final (name, text, html, expected) in [
    (
      'keeps repeated labels with distinct destinations',
      "Guide: Guide, Guide.",
      "<p>Guide: <a href=\"https://example.com/start\">Guide</a>, <a href=\"https://example.com/end\">Guide</a>.</p>",
      "Guide: [Guide](https://example.com/start), [Guide](https://example.com/end).",
    ),
    (
      'keeps nested labels, punctuation and native clipboard line breaks',
      "First line\n\nRead [the guide] & notes",
      "<p>First line</p><p>Read <a href=\"https://example.com/guide(part)?a=1&amp;b=2\"><strong>[the guide]</strong></a> &amp; notes</p>",
      "First line\n\nRead [\\[the guide\\]](https://example.com/guide\\(part\\)?a=1&amp;b=2) & notes",
    ),
    (
      'keeps linked identifiers inside code samples as code',
      "pub fn new(v: Vec<u8>) -> Self",
      "<pre><code>pub fn new(v: <a href=\"https://doc.rust-lang.org/std/vec/struct.Vec.html\">Vec</a>&lt;<a href=\"https://doc.rust-lang.org/std/primitive.u8.html\">u8</a>&gt;) -&gt; Self</code></pre>",
      "pub fn new(v: Vec<u8>) -> Self",
    ),
    (
      'keeps mailto links whose address has spaces',
      "Email Jane today",
      "<p><a href=\"mailto:Jane Doe &lt;jane@example.com&gt;\">Email Jane</a> today</p>",
      "[Email Jane](mailto:Jane%20Doe%20<jane@example.com>) today",
    ),
    (
      'keeps query-like text outside a pasted link',
      "See https://example.com/api/?view=full",
      "<p>See <a href=\"https://example.com/api/\">https://example.com/api/</a>?view=full</p>",
      "See [https://example.com/api/](https://example.com/api/)?view=full",
    ),
    (
      'keeps bare web addresses that URL normalization rewrites',
      "See https://t3.codes, https://de.wikipedia.org/wiki/Straße, https://T3.CODES/docs, https://t3.codes:443/docs, http://t3.codes:80/docs, https://t3.codes?q=1, and https://t3.codes#top.",
      "<p>See <a href=\"https://t3.codes/\">https://t3.codes</a>, <a href=\"https://de.wikipedia.org/wiki/Stra%C3%9Fe\">https://de.wikipedia.org/wiki/Straße</a>, <a href=\"https://t3.codes/docs\">https://T3.CODES/docs</a>, <a href=\"https://t3.codes/docs\">https://t3.codes:443/docs</a>, <a href=\"http://t3.codes/docs\">http://t3.codes:80/docs</a>, <a href=\"https://t3.codes/?q=1\">https://t3.codes?q=1</a>, and <a href=\"https://t3.codes/#top\">https://t3.codes#top</a>.</p>",
      "See https://t3.codes, https://de.wikipedia.org/wiki/Straße, https://T3.CODES/docs, https://t3.codes:443/docs, http://t3.codes:80/docs, https://t3.codes?q=1, and https://t3.codes#top.",
    ),
    (
      'keeps links inside a numbered list whose plain text writes the numbers',
      "1. Docs\n2. Site",
      "<ol><li><a href=\"https://example.com/docs\">Docs</a></li><li><a href=\"https://example.com/site\">Site</a></li></ol>",
      "1. [Docs](https://example.com/docs)\n2. [Site](https://example.com/site)",
    ),
    (
      'keeps links inside a bulleted list whose plain text writes the bullets',
      "• Docs\n• Site",
      "<ul><li><a href=\"https://example.com/docs\">Docs</a></li><li><a href=\"https://example.com/site\">Site</a></li></ul>",
      "• [Docs](https://example.com/docs)\n• [Site](https://example.com/site)",
    ),
  ]) {
    test(name, () => expect(withPastedLinks(text, html), expected));
  }
}
