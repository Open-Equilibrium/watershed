import Cocoa
import FlutterMacOS
import ImageIO
import Network
import UniformTypeIdentifiers
import WebKit
import XCTest

@testable import Liquid

class RunnerTests: XCTestCase {
  func testThreadNotificationTellsTheThreadAndStaysSilent() throws {
    let thread = [
      "environment": "env-1", "thread": "one", "title": "Thread completed", "body": "Fix login",
    ]
    let content = try XCTUnwrap(threadNotificationContent(thread))
    XCTAssertEqual(content.title, "Thread completed")
    XCTAssertEqual(content.body, "Fix login")
    XCTAssertNil(content.sound)
    XCTAssertEqual(
      content.userInfo as? [String: String], ["environment": "env-1", "thread": "one"])
    XCTAssertNil(threadNotificationContent(["thread": "one"]))
    let elsewhere = thread.merging(["environment": "env-2"]) { $1 }
    XCTAssertNotEqual(
      threadNotificationIdentifier(thread), threadNotificationIdentifier(elsewhere))
  }

  private func sealedPage(_ scripts: [String], office: Bool = false, _ check: String) throws
    -> [String]
  {
    final class Page: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
      var told: [String] = []
      var asked: [String] = []
      let assets = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../assets")
      func userContentController(
        _ controller: WKUserContentController, didReceive message: WKScriptMessage
      ) {
        let said = "\(message.body)"
        guard said.hasPrefix("part:") else { return told.append(said) }
        let part = String(said.dropFirst(5))
        let file = assets.appendingPathComponent(
          part.hasPrefix("previews/") ? part : "office/\(part)")
        let content = (try? Data(contentsOf: file))?.base64EncodedString() ?? ""
        message.webView?.evaluateJavaScript("engine.part('\(part)', '\(content)'); 0")
      }
      func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
      ) {
        let url = action.request.url?.absoluteString ?? ""
        if url != "about:blank" { asked.append(url) }
        decisionHandler(["about:blank", "about:srcdoc"].contains(url) ? .allow : .cancel)
      }
    }
    let page = Page()
    let source = try (["seal"] + scripts).map {
      try String(
        contentsOf: page.assets.appendingPathComponent("previews/\($0).js"), encoding: .utf8)
    }.joined(separator: "\n")
    let sources = office ? "blob: 'wasm-unsafe-eval'" : ""
    let policy =
      "script-src 'nonce-n' \(sources); " + (office ? "worker-src blob:" : "media-src blob:")
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = .nonPersistent()
    configuration.userContentController.add(page, name: "told")
    let webView = WKWebView(
      frame: NSRect(x: 0, y: 0, width: 400, height: 400), configuration: configuration)
    webView.navigationDelegate = page
    webView.loadHTMLString(
      """
      <!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy"
      content="default-src 'none'; \(policy); img-src blob: data:; font-src blob: data:;
      style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><body>
      <script nonce="n">\(source)
      sealPage("\(sources)");
      const report = (line) => webkit.messageHandlers.told.postMessage(line);
      const told = [], waiting = [];
      const tell = (message) => (waiting.length ? waiting.shift()(message) : told.push(message));
      const next = () => new Promise((resolve) =>
        told.length ? resolve(told.shift()) : waiting.push(resolve));
      const zipped = (files) => {
        const parts = [], names = [];
        let at = 0;
        const add = (list, name, body, signature, lead) => {
          const label = new TextEncoder().encode(name), sum = crc32(body), size = body.length;
          const fields = [20, 0, 0, 0, 0, sum & 65535, sum >>> 16, size & 65535, size >>> 16,
            size & 65535, size >>> 16, label.length, 0];
          if (lead) fields.unshift(20);
          if (lead) fields.push(0, 0, 0, 0, 0, at & 65535, at >>> 16);
          const head = new Uint16Array([0x4b50, signature, ...fields]);
          list.push(new Uint8Array(head.buffer), label);
          return head.byteLength + label.length;
        };
        for (const [name, content] of files) {
          const body = typeof content === 'string' ? new TextEncoder().encode(content) : content;
          add(names, name, body, 0x0201, true);
          at += add(parts, name, body, 0x0403, false) + body.length;
          parts.push(body);
        }
        const size = names.reduce((sum, part) => sum + part.length, 0);
        const end = new Uint16Array([0x4b50, 0x0605, 0, 0, files.length, files.length,
          size & 65535, size >>> 16, at & 65535, at >>> 16, 0]);
        const all = [...parts, ...names, new Uint8Array(end.buffer)];
        const bytes = new Uint8Array(all.reduce((sum, part) => sum + part.length, 0));
        all.reduce((offset, part) => (bytes.set(part, offset), offset + part.length), 0);
        return bytes;
      };
      const blank = async (width, height) => {
        const rows = new Blob([new Uint8Array(height * (1 + Math.ceil(width / 8)))]).stream();
        const data = await new Response(rows.pipeThrough(new CompressionStream('deflate'))).arrayBuffer();
        const number = (value) => [24, 16, 8, 0].map((shift) => (value >>> shift) & 255);
        const parts = [['IHDR', [...number(width), ...number(height), 1, 0, 0, 0, 0]],
          ['IDAT', new Uint8Array(data)], ['IEND', []]];
        return Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10, ...parts.flatMap(([name, content]) => {
          const named = Uint8Array.from([...new TextEncoder().encode(name), ...content]);
          return [...number(content.length), ...named, ...number(crc32(named))];
        })]);
      };
      (async () => { \(check) })().catch((cause) => report(`${cause}`)).then(() => report('done'));
      </script>
      """, baseURL: nil)
    spin(until: { page.told.last == "done" })
    return page.told.dropLast() + page.asked
  }

  func testAHostileBookIsShownWithoutRunningOrLoadingAnything() throws {
    let told = try sealedPage(
      ["unpack", "image_size", "epub_media", "epub", "reader"],
      #"""
      const away = 'http://127.0.0.1:9/';
      const bytes = zipped([
        ['META-INF/container.xml', '<container><rootfile full-path="book.opf"/></container>'],
        ['book.opf', '<package><manifest><item id="a" href="a.xhtml" ' +
          'media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" ' +
          'media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/>' +
          '<itemref idref="b"/></spine></package>'],
        ['a.css', `@import url(${away}d.css); @import "${away}e.css"; p { color: rgb(1, 2, 3); background: url(${away}c.png) }`],
        ['a.xhtml', `<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title>
          <link rel="stylesheet" href="a.css"/><script>parent.ran = 'head'</` + `script>
          <meta http-equiv="refresh" content="0;url=${away}"/><base href="${away}"/></head>
          <body onload="parent.ran = 'load'"><p id="p">Text</p>
          <img src="none.png" onerror="parent.ran = 'image'"/><img src="${away}a.png"/>
          <iframe src="${away}"></iframe><a id="run" href="javascript:parent.ran = 'link'">run</a>
          <svg xmlns="http://www.w3.org/2000/svg"><script>parent.ran = 'svg'</` + `script></svg>
          <a id="next" href="b.xhtml">next</a><a id="out" href="https://example.com/">out</a>
          </body></html>`],
        ['b.xhtml', '<p>Tag soup<br><b>bold'],
      ]);
      const engine = startReader({ bytes, name: 'Book', look: { dark: false } }, tell);
      const book = await next();
      report(`${book.type} ${book.chapters.length} ${(await next()).title}`);
      const inner = () => document.querySelector('iframe').contentDocument;
      const view = inner().defaultView;
      report(view.getComputedStyle(inner().getElementById('p')).color);
      report(`${inner().querySelectorAll('script, iframe, base, link, [onload], [onerror]').length}`);
      report(`${inner().getElementById('run').hasAttribute('href')}`);
      for (const link of ['next', 'out']) inner().getElementById(link).click();
      await new Promise((resolve) => setTimeout(resolve, 300));
      report(`${self.ran} ${view.performance.getEntriesByType('resource').length}`);
      engine.follow(1);
      report((await next()).url);
      engine.follow(0);
      report(`${(await next()).index} ${inner().body.textContent}`);
      """#)
    XCTAssertEqual(
      told,
      [
        "book 2 One", "rgb(1, 2, 3)", "0", "false", "undefined 0", "https://example.com/",
        "1 Tag soupbold", "about:srcdoc", "about:blank#link-0", "about:blank#link-1",
        "about:srcdoc",
      ])
  }

  func testStyleSheetsThatImportEachOtherAreReadOnceAndWithinABudget() throws {
    let told = try sealedPage(
      ["unpack", "image_size", "epub_media", "epub", "reader"],
      #"""
      const chapter = (name, head) => [`${name}.xhtml`, `<html xmlns="http://www.w3.org/1999/xhtml">
        <head><title>${name}</title>${head}</head><body><p id="p">Text</p></body></html>`];
      const item = (name) => `<item id="${name}" href="${name}.xhtml" media-type="application/xhtml+xml"/>`;
      const link = (name) => `<link rel="stylesheet" href="${name}.css"/>`;
      const fan = Array.from({ length: 5 }, (_, at) => [`${at}.css`, `@import "${at + 1}.css";\n`.repeat(12)]);
      const long = (part) => `<style>${part.repeat(200000)}</style>`;
      const picture = document.createElement('canvas');
      const pixel = fromBase64(picture.toDataURL('image/png').split(',')[1]);
      const bytes = zipped([
        ['META-INF/container.xml', '<container><rootfile full-path="book.opf"/></container>'],
        ['book.opf', `<package><manifest>${item('ring')}${item('fan')}</manifest>
          <spine><itemref idref="ring"/><itemref idref="fan"/></spine></package>`],
        chapter('ring', link('a')), chapter('fan', link('0') + long('url(') + long('/*') + long('url( ')),
        ['a.css', '@import "b.css"; p { color: rgb(1, 2, 3) }'], ['p.png', pixel],
        ['b.css', '@import url(a.css); @import "b.css"; p { font-size: 33px; background: url( p.png ) }'],
        ...fan, ['5.css', `p { color: red }${' '.repeat(100000)}`],
      ]);
      const engine = startReader({ bytes, name: 'Book', look: { dark: false } }, tell);
      await next();
      report((await next()).title);
      const inner = () => document.querySelector('iframe').contentDocument;
      const { color, fontSize, backgroundImage } = inner().defaultView.getComputedStyle(inner().getElementById('p'));
      report(`${color} ${fontSize} ${backgroundImage.startsWith('url("blob:')}`);
      const from = performance.now();
      engine.show(1, null);
      report(`${(await next()).title} ${performance.now() - from < 5000}`);
      """#)
    XCTAssertEqual(
      told, ["ring", "rgb(1, 2, 3) 33px true", "fan true", "about:srcdoc", "about:srcdoc"])
  }

  private func listening(_ check: (UInt16) throws -> [String]) throws -> ([String], Int) {
    let listener = try NWListener(using: .tcp, on: .any)
    var reached = 0
    listener.newConnectionHandler = { connection in
      reached += 1
      connection.cancel()
    }
    listener.start(queue: .main)
    defer { listener.cancel() }
    spin(until: { listener.port.map { $0.rawValue != 0 } ?? false })
    let told = try check(XCTUnwrap(listener.port).rawValue)
    return (told, reached)
  }

  func testADiagramIsDrawnWithoutLinksImagesMarkupOrNetwork() throws {
    let (told, reached) = try listening { port in
      try sealedPage(
        ["unpack", "pele", "mermaid"],
        "const away = 'http://127.0.0.1:\(port)/';\n"
          + #"""
          const engine = startDiagrams({}, tell);
          const colors = { bg: '#ffffff', fg: '#000000' };
          const drawn = async (source) => {
            engine.draw({ source, colors, room: 600, density: 2, font: 'serif', mono: 'monospace', large: false });
            const { type, image, width } = await next();
            if (!image) return report(type);
            const picture = await createImageBitmap(new Blob([fromBase64(image)]));
            const canvas = document.createElement('canvas');
            [canvas.width, canvas.height] = [picture.width, picture.height];
            const context = canvas.getContext('2d');
            context.drawImage(picture, 0, 0);
            const { data } = context.getImageData(0, 0, picture.width, picture.height);
            let dark = 0;
            for (let at = 0; at < data.length; at += 4) dark += data[at + 3] > 128 && data[at + 1] < 128;
            report(`${type} ${picture.width === Math.round(width * 2)} ${dark > 100}`);
          };
          await drawn('flowchart LR\n A --> B');
          await drawn(`flowchart LR\n A["<img src='${away}a.png'>"] --> B\n click A "${away}c"\n ` +
            `style A fill:red\n C@{ img: "${away}b.png" }`);
          await drawn('no diagram');
          const root = cleanDiagram(`<svg xmlns="http://www.w3.org/2000/svg" onload="fetch('${away}')">` +
            `<style>@import '${away}e'</style><script>fetch('${away}')<\/script><image href="${away}f"/>` +
            `<a href="${away}g"><text>go</text></a><foreignObject><img xmlns="http://www.w3.org/1999/xhtml" ` +
            `src="${away}h"/></foreignObject><rect href="${away}i" fill="url(${away}j)" x="1"/></svg>`);
          report(new XMLSerializer().serializeToString(root));
          """#)
    }
    XCTAssertEqual(
      told,
      [
        "drawn true true", "drawn true true", "failed",
        #"<svg xmlns="http://www.w3.org/2000/svg"><rect x="1"/></svg>"#,
      ])
    XCTAssertEqual(reached, 0)
  }

  func testTheOfficeViewerOpensAWordFileAndReachesNoNetwork() throws {
    let (told, reached) = try listening { port in
      try sealedPage(
        [
          "unpack", "crypt", "xml", "external_url", "workbook", "word_parts", "office_lock",
          "office_archive", "office",
        ], office: true,
        "const port = \(port);\n"
          + #"""
          const types = 'http://schemas.openxmlformats.org/package/2006/';
          const office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships/';
          const main = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml';
          const bytes = zipped([
            ['[Content_Types].xml', `<Types xmlns="${types}content-types"><Default Extension="rels" ` +
              'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>' +
              `<Default Extension="xml" ContentType="${main}"/></Types>`],
            ['_rels/.rels', `<Relationships xmlns="${types}relationships"><Relationship Id="r" ` +
              `Type="${office}officeDocument" Target="word/document.xml"/></Relationships>`],
            ['word/document.xml', '<w:document xmlns:w="http://schemas.openxmlformats.org/' +
              'wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Text</w:t></w:r></w:p></w:body>' +
              '</w:document>'],
          ]);
          const look = { dark: false };
          self.engine = startOffice({ bytes, kind: 'docx', name: 'a.docx', look }, (message) =>
            message.type === 'part' ? report(`part:${message.path}`) : tell(message));
          report((await next()).type);
          const shown = await next();
          report(`${shown.type} ${shown.count ?? shown.code} ${shown.more}`);
          const reach = async (port) => {
            const away = `127.0.0.1:${port}/`;
            const opened = new Promise((resolve) => {
              try {
                const socket = new WebSocket(`ws://${away}`);
                socket.onopen = () => resolve('yes');
                socket.onerror = () => resolve('no');
              } catch {
                resolve('no');
              }
            });
            const fetched = await fetch(`http://${away}`).then(() => 'yes', () => 'no');
            const imported = await import(`http://${away}a.js`).then(() => 'yes', () => 'no');
            return [fetched, imported, await opened, typeof webkit].join(' ');
          };
          report(await reach(port));
          const script = `(${reach})(${port}).then((line) => postMessage(line))`;
          const url = URL.createObjectURL(new Blob([script], { type: 'text/javascript' }));
          const worker = new Worker(url, { type: 'module' });
          report(await new Promise((resolve) => (worker.onmessage = ({ data }) => resolve(data))));
          """#)
    }
    XCTAssertEqual(
      told, ["prepared", "pages 1 false", "no no no object", "no no no undefined"])
    XCTAssertEqual(reached, 0)
  }

  func testAnArchiveOpensInsideTheSealedPage() throws {
    let told = try sealedPage(
      ["unpack", "disk", "image_size", "archive"],
      #"""
      const canvas = Object.assign(document.createElement('canvas'), { width: 30, height: 20 });
      const picture = fromBase64(canvas.toDataURL('image/png').split(',')[1]);
      const huge = await blank(5000, 5000);
      report(`${(await createImageBitmap(new Blob([huge]))).width}`);
      const bytes = zipped([['../notes/a.txt', 'one'], ['b.txt', 'two'], ['c.png', picture], ['d.png', huge],
        ['e.png', picture.slice(0, 40)]]);
      const engine = startArchive({ name: 'a.zip', bytes, size: bytes.length }, tell);
      const { entries } = await next();
      report(entries.map(({ path, size }) => `${path} ${size}`).slice(0, 2).join(', ') + ` of ${entries.length}`);
      engine.read(1);
      report(atob((await next()).content));
      for (const at of [2, 3, 4, 1]) {
        engine.read(at);
        const { picture, failed, content } = await next();
        const shown = document.querySelector('img');
        report(`${picture ?? failed ?? atob(content)} ${shown?.naturalWidth}x${shown?.naturalHeight}`);
      }
      """#)
    XCTAssertEqual(
      told,
      [
        "5000", "notes/a.txt 3, b.txt 3 of 5", "two", "true 30x20",
        "picture-unreadable undefinedxundefined", "picture-unreadable undefinedxundefined",
        "two undefinedxundefined",
      ])
  }

  func testAPictureLeftWhileItLoadedNeverReplacesTheNext() throws {
    let told = try sealedPage(
      ["unpack", "disk", "image_size", "archive"],
      #"""
      let arrive;
      const slow = new Promise((resolve) => (arrive = resolve));
      const pictures = [['slow.png', () => slow], ['quick.png', async () => blank(30, 20)]];
      readArchive = () => pictures.map(([path, read]) => ({ path, size: 1, read }));
      const engine = startArchive({ name: 'a.zip', bytes: new Uint8Array(1) }, tell);
      await next();
      engine.read(0);
      engine.read(1);
      report(`${(await next()).at}`);
      arrive(await blank(8, 8));
      report(`${(await next()).at} ${document.querySelector('img').naturalWidth}`);
      """#)
    XCTAssertEqual(told, ["1", "0 30"])
  }

  func testABookShowsNoPictureItCannotMeasure() throws {
    let told = try sealedPage(
      ["unpack", "image_size", "epub_media", "epub", "reader"],
      #"""
      const hex = (bytes) => Array.from(bytes, (byte) => `%${byte.toString(16).padStart(2, '0')}`).join('');
      const escaped = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');
      const ways = (bytes) => {
        const plain = `data:image/png;base64,${toBase64(bytes)}`;
        const drawing = `<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><image href="${plain}"/></svg>`;
        const inside = `<svg xmlns="http://www.w3.org/2000/svg"><style>rect{fill:url(\\64 ata:image/png;base64,${toBase64(bytes)})}</style></svg>`;
        return [`url("${plain}")`, `url(data:image/png,${hex(bytes)})`, `url("data:,${hex(bytes)}")`,
          `url("DATA:image/svg+xml;base64,${btoa(drawing)}")`, `url(data:image/svg+xml,${encodeURIComponent(inside).replaceAll("'", '%27').replaceAll('(', '%28').replaceAll(')', '%29')})`,
          `image-set("${plain}" 1x)`, `u\\72l("${plain}")`];
      };
      const small = ways(await blank(3, 3));
      const huge = ways(await blank(5000, 5000));
      const chapter = (name, styles) => [`${name}.xhtml`, `<html xmlns="http://www.w3.org/1999/xhtml"><head><title>${name}</title>
        ${styles.map((value, at) => `<style>#p${at}{background-image:${escaped(value)}}</style>`).join('')}</head><body>
        ${styles.map((_, at) => `<p id="p${at}">Text</p>`).join('')}
        ${styles.slice(0, 5).map((value) => `<img src="${escaped(value.slice(4, -1).replace(/^"|"$/g, ''))}"/>`).join('')}
        <img src="${name}.svg"/></body></html>`];
      const picture = (bytes) => `<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">
        <image width="9" height="9" href="&#100;ata:image/png;base64,${toBase64(bytes)}"/></svg>`;
      const item = (name) => `<item id="${name}" href="${name}.xhtml" media-type="application/xhtml+xml"/>`;
      const bytes = zipped([
        ['META-INF/container.xml', '<container><rootfile full-path="book.opf"/></container>'],
        ['book.opf', `<package><manifest>${item('small')}${item('huge')}</manifest>
          <spine><itemref idref="small"/><itemref idref="huge"/></spine></package>`],
        chapter('small', small), chapter('huge', huge),
        ['small.svg', picture(await blank(3, 3))], ['huge.svg', picture(await blank(5000, 5000))],
      ]);
      const engine = startReader({ bytes, name: 'Book', look: { dark: false } }, tell);
      await next();
      const shown = () => {
        const page = document.querySelector('iframe').contentDocument;
        const behind = [...page.querySelectorAll('p')].map((line) => page.defaultView.getComputedStyle(line).backgroundImage);
        return [...behind, ...[...page.querySelectorAll('img')].map((image) => image.getAttribute('src') ?? 'none')]
          .map((value) => (/blob:/.test(value) ? 'blob' : /data:image/.test(value) ? 'data' : 'none')).join(' ');
      };
      await next();
      report(shown());
      engine.show(1, null);
      await next();
      report(shown());
      """#)
    XCTAssertEqual(
      Array(told.prefix(2)),
      [
        "blob blob blob blob blob data data blob blob blob blob blob blob",
        "none none none none none none none none none none none none none",
      ])
  }

  func testAClosedPreviewEndsAPageThatNeverStops() throws {
    final class Listener: NSObject, WKScriptMessageHandler {
      var heard = false
      func userContentController(
        _ controller: WKUserContentController, didReceive message: WKScriptMessage
      ) { heard = true }
    }
    for script in ["", "for (;;);"] {
      let listener = Listener()
      let configuration = WKWebViewConfiguration()
      configuration.userContentController.add(listener, name: "begun")
      let webView = WKWebView(frame: .zero, configuration: configuration)
      webView.loadHTMLString(
        "<script>setTimeout(() => { webkit.messageHandlers.begun.postMessage(0); \(script) })</script>",
        baseURL: nil)
      spin(until: { listener.heard })
      let process = try XCTUnwrap(pageProcessIdentifier(of: webView))
      endPage(webView) { [] }
      spin(until: { kill(process, 0) != 0 })
      XCTAssertNotEqual(kill(process, 0), 0)
      XCTAssertNil(pageProcessIdentifier(of: webView))
    }
    let early = WKWebView(frame: .zero)
    early.loadHTMLString("<script>for (;;);</script>", baseURL: nil)
    endPage(early) { [] }
    RunLoop.main.run(until: Date().addingTimeInterval(3))
    XCTAssertNil(pageProcessIdentifier(of: early))
  }

  func testAClosedPreviewSparesAPageThatSharesItsProcess() throws {
    final class Opener: NSObject, WKUIDelegate {
      var opened: WKWebView?
      func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
        for action: WKNavigationAction, windowFeatures: WKWindowFeatures
      ) -> WKWebView? {
        opened = WKWebView(frame: .zero, configuration: configuration)
        return opened
      }
    }
    let opener = Opener()
    let staying = WKWebView(frame: .zero)
    staying.configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
    staying.uiDelegate = opener
    staying.loadHTMLString("<script>open('about:blank')</script>", baseURL: nil)
    spin(until: { opener.opened.flatMap(pageProcessIdentifier) != nil })
    let closing = try XCTUnwrap(opener.opened)
    let process = try XCTUnwrap(pageProcessIdentifier(of: staying))
    XCTAssertEqual(pageProcessIdentifier(of: closing), process)
    endPage(closing) { [staying, closing] }
    RunLoop.main.run(until: Date().addingTimeInterval(1))
    XCTAssertEqual(kill(process, 0), 0)
    endPage(staying) { [] }
    spin(until: { kill(process, 0) != 0 })
    XCTAssertNotEqual(kill(process, 0), 0)
  }

  func testAClosedPreviewIsEmptiedWhenItsProcessCannotBeEnded() throws {
    for unreachable: pid_t? in [nil, pid_t.max] {
      let webView = WKWebView(frame: .zero)
      webView.loadHTMLString("<title>Text</title>", baseURL: nil)
      spin(until: { webView.title == "Text" })
      endPage(webView, tries: 1, processOf: { _ in unreachable }) { [] }
      spin(until: { webView.title == "" && !webView.isLoading })
    }
  }

  func testAPageTellsNothingLongerThanItsLimit() throws {
    let told = try sealedPage(
      [],
      #"""
      const say = tellWithin(20, report);
      say({ type: 'short' });
      say({ type: 'much longer than that' });
      const around = {};
      say(Object.assign(around, { around }));
      """#)
    XCTAssertEqual(
      told, [#"{"type":"short"}"#, #"{"type":"oversized"}"#, #"{"type":"oversized"}"#])
  }

  func testALinkWaitsUntilLiquidListensAndLaterOnesArriveAtOnce() throws {
    let links = IncomingLinks()
    let link = try XCTUnwrap(URL(string: "liquid://thread/env-1/one"))
    links.receive([link, try XCTUnwrap(URL(string: "https://example.com"))])
    var opened: [String] = []
    XCTAssertEqual(links.listen { opened.append($0) }, link.absoluteString)
    XCTAssertNil(links.waiting)
    links.receive([link])
    let long = "liquid://thread/env-1/" + String(repeating: "a", count: IncomingLinks.limit)
    links.receive([try XCTUnwrap(URL(string: long))])
    XCTAssertEqual(opened, [link.absoluteString, ""])
  }

  func testLiquidOpensItsOwnLinks() throws {
    let types = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]]
    XCTAssertEqual(types?.first?["CFBundleURLSchemes"] as? [String], ["liquid"])
  }

  func testACopyWithNothingToWriteLeavesTheClipboardAsItWas() {
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    XCTAssertTrue(writeClipboard(["text": "kept", "html": "<b>kept</b>"], to: board))
    XCTAssertFalse(writeClipboard([:], to: board))
    XCTAssertFalse(writeClipboard(["text": 1, "image": "no"], to: board))
    XCTAssertEqual(board.string(forType: .string), "kept")
    XCTAssertEqual(board.string(forType: .html), "<b>kept</b>")
  }

  func testRefusedHelperShowsItsOwnMessage() {
    let refusal = helperRefusal(status: 1, said: Data("  Caps Lock is still held by Liquid\n".utf8))
    XCTAssertEqual(refusal.localizedDescription, "Caps Lock is still held by Liquid")

    let silent = helperRefusal(status: 3, said: Data())
    XCTAssertEqual(silent.localizedDescription, "the Liquid key helper failed with status 3")
  }

  func testHelperWritingMoreThanAPipeHoldsIsReportedNotTimedOut() throws {
    let directory = FileManager.default.temporaryDirectory
      .appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    let helper = directory.appendingPathComponent("helper")
    try """
    #!/bin/sh
    echo 'Caps Lock is still held by Liquid' >&2
    yes e | head -c 1048576 >&2
    exit 1

    """.write(to: helper, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: helper.path)

    let started = Date()
    XCTAssertThrowsError(try runHelper("--remove", at: helper)) { error in
      XCTAssertTrue(
        error.localizedDescription.hasPrefix("Caps Lock is still held by Liquid"),
        error.localizedDescription)
    }
    XCTAssertLessThan(Date().timeIntervalSince(started), 5)
  }

  func testSeparatePreviewHoldsThePageScaledAtItsShapeAndGivesItBack() {
    let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 1000, height: 500))
    webView.autoresizingMask = [.minXMargin, .maxYMargin]
    let resizing = webView.autoresizingMask
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: " Docs ") { closed += 1 }
    let panel = preview.panel
    XCTAssertEqual(panel.title, "Preview · Docs")
    XCTAssertEqual(panel.level, .floating)
    XCTAssertTrue(webView.superview === panel.contentView)
    let content = panel.contentView!.bounds.size
    XCTAssertEqual(content.width / content.height, 2, accuracy: 0.01)
    XCTAssertEqual(webView.pageZoom, content.width / 1000, accuracy: 0.001)

    panel.setContentSize(NSSize(width: 600, height: 300))
    XCTAssertEqual(webView.pageZoom, 0.6, accuracy: 0.001)

    panel.performClose(nil)
    XCTAssertEqual(closed, 1)
    XCTAssertNil(webView.superview)
    XCTAssertEqual(webView.pageZoom, 1)
    XCTAssertEqual(webView.autoresizingMask, resizing)
  }

  func testSeparatePreviewClosedByLiquidDoesNotReportItself() {
    let webView = WKWebView(frame: .zero)
    var closed = 0
    let preview = SeparatePreview(webView: webView, title: nil) { closed += 1 }
    XCTAssertEqual(preview.panel.title, "Browser preview")
    preview.close()
    XCTAssertEqual(closed, 0)
    XCTAssertNil(webView.superview)
  }

  func testSeparateSizeKeepsTheAreaAndNeverShrinksBelowTheMinimum() {
    let wide = separateFittedSize(NSSize(width: 480, height: 320), aspect: 2)
    XCTAssertEqual(wide.width / wide.height, 2, accuracy: 0.01)
    XCTAssertEqual(wide.width * wide.height, 480 * 320, accuracy: 2000)
    XCTAssertEqual(separateFittedSize(.zero, aspect: 2), NSSize(width: 320, height: 160))
    XCTAssertEqual(
      separateFittedSize(NSSize(width: 100, height: 50), aspect: 2), NSSize(width: 320, height: 160)
    )
  }

  func testClosingASeparatePreviewCancelsAnOpenStillWaitingForThePage() {
    let webView = WKWebView(frame: .zero)
    let browser = NSView()
    browser.addSubview(webView)
    let previews = SeparatePreviews { _ in }
    let answered = expectation(description: "the open answers")
    previews.open(webView, id: 1, title: nil) { failure in
      XCTAssertNil(failure)
      answered.fulfill()
    }
    previews.close(1)
    webView.removeFromSuperview()
    wait(for: [answered], timeout: 2)
    XCTAssertNil(previews.shown[1])
    XCTAssertNil(webView.superview)
  }

  private let page = PageFrame(main: true, origin: "https://a.dev:0")

  private func mouseDown(at location: NSPoint = .zero, in window: NSWindow? = nil) throws
    -> NSEvent
  {
    try XCTUnwrap(
      NSEvent.mouseEvent(
        with: .leftMouseDown, location: location, modifierFlags: [], timestamp: 0,
        windowNumber: window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1,
        pressure: 1))
  }

  func testAPressOnThePageCountsOnceNotForLongAndOnlyForItsFrame() throws {
    let press = PersonPress()
    let advert = PageFrame(main: false, origin: "https://ads.dev:0")
    XCTAssertFalse(press.take(by: page, now: 0))
    press.note(try mouseDown(), now: 10)
    XCTAssertFalse(press.take(by: page, now: 11))
    press.landed(in: page)
    XCTAssertFalse(press.take(by: advert, now: 11))
    XCTAssertFalse(press.take(by: nil, now: 11))
    XCTAssertTrue(press.take(by: page, now: 11))
    XCTAssertFalse(press.take(by: page, now: 11))
    press.note(try mouseDown(), now: 20)
    press.landed(in: page)
    XCTAssertFalse(press.take(by: page, now: 26))
    let escape = try XCTUnwrap(
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
        context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
        isARepeat: false, keyCode: 53))
    press.note(escape, now: 30)
    press.landed(in: page)
    XCTAssertFalse(press.take(by: page, now: 30))
  }

  func testAPressOnACardOverThePageDoesNotReachThePage() throws {
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 200, height: 200), styleMask: [.titled],
      backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 200, height: 200))
    let card = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 50))
    window.contentView?.addSubview(webView)
    window.contentView?.addSubview(card)
    guardBrowser(webView) { _ in }
    let made = try XCTUnwrap(browserGuard(of: webView))
    XCTAssertTrue(made.reaches(try mouseDown(at: NSPoint(x: 100, y: 150), in: window)))
    XCTAssertFalse(made.reaches(try mouseDown(at: NSPoint(x: 100, y: 25), in: window)))
  }

  func testANewPageEndsThePressMadeOnTheOneBefore() throws {
    let webView = WKWebView(frame: .zero)
    var heard: [BrowserRequest] = []
    guardBrowser(webView) { heard.append($0) }
    let made = try XCTUnwrap(browserGuard(of: webView))
    let file = try XCTUnwrap(URL(string: "https://a.dev/a.zip"))
    made.press.note(try mouseDown())
    made.press.landed(in: page)
    made.webView(webView, didCommit: nil)
    XCTAssertFalse(made.mayDownload(file, name: nil, by: page, resumable: true))
    XCTAssertEqual(heard, [.offer(file, name: "a.zip")])
  }

  func testADownloadOnlyThePageCanAskForIsExplainedOnceAndNotOffered() throws {
    let webView = WKWebView(frame: .zero)
    var heard: [BrowserRequest] = []
    guardBrowser(webView) { heard.append($0) }
    let made = try XCTUnwrap(browserGuard(of: webView))
    let file = try XCTUnwrap(URL(string: "https://a.dev/export"))
    for _ in 1...2 {
      XCTAssertFalse(made.mayDownload(file, name: "a.csv", by: page, resumable: false))
    }
    XCTAssertEqual(heard.count, 1)
    guard case .failed("a.csv", _) = heard.first else { return XCTFail("nothing was explained") }
  }

  func testAPageAsksOnlyForWebAddressesAndAttachments() throws {
    var post = URLRequest(url: URL(string: "https://a.dev")!)
    XCTAssertTrue(opensAsTab(post))
    post.httpMethod = "POST"
    XCTAssertFalse(opensAsTab(post))
    XCTAssertFalse(opensAsTab(URLRequest(url: URL(string: "file:///etc/hosts")!)))
    let response = { (disposition: String) in
      HTTPURLResponse(
        url: URL(string: "https://a.dev/a.pdf")!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Disposition": disposition])!
    }
    XCTAssertTrue(isAttachment(response(" Attachment; filename=a.pdf")))
    XCTAssertFalse(isAttachment(response("inline")))
  }

  func testTheBrowserGuardStandsBeforeThePluginsDelegatesAndPassesTheRestOn() throws {
    final class Plugin: NSObject, WKNavigationDelegate {
      func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {}
    }
    final class Dialogs: NSObject, WKUIDelegate {
      func webViewDidClose(_ webView: WKWebView) {}
    }
    let plugin = Plugin()
    let dialogs = Dialogs()
    let webView = WKWebView(frame: .zero)
    webView.navigationDelegate = plugin
    webView.uiDelegate = dialogs
    guardBrowser(webView) { _ in }
    let made = try XCTUnwrap(browserGuard(of: webView))
    XCTAssertTrue(webView.navigationDelegate === made)
    XCTAssertTrue(webView.uiDelegate === made)
    XCTAssertFalse(webView.configuration.preferences.javaScriptCanOpenWindowsAutomatically)
    let finished = #selector(WKNavigationDelegate.webView(_:didFinish:))
    XCTAssertTrue(made.responds(to: finished))
    XCTAssertTrue(made.forwardingTarget(for: finished) as AnyObject === plugin)
    let closed = #selector(WKUIDelegate.webViewDidClose(_:))
    XCTAssertTrue(made.responds(to: closed))
    XCTAssertTrue(made.forwardingTarget(for: closed) as AnyObject === dialogs)
    for selector in [
      "webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:",
      "webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:",
      "webView:decidePolicyForNavigationAction:decisionHandler:",
      "webView:decidePolicyForNavigationResponse:decisionHandler:",
      "webView:navigationResponse:didBecomeDownload:",
    ] {
      XCTAssertTrue(BrowserGuard.instancesRespond(to: Selector(selector)), selector)
    }
    XCTAssertFalse(made.responds(to: #selector(NSWindowDelegate.windowDidResize(_:))))
  }

  func testADownloadOverTheLimitIsRefusedBeforeItStarts() {
    var heard: [BrowserRequest] = []
    var ended = 0
    let download = BrowserDownload(limit: 10, report: { heard.append($0) }) { _ in ended += 1 }
    let large = URLResponse(
      url: URL(string: "https://a.dev/a.zip")!, mimeType: nil, expectedContentLength: 11,
      textEncodingName: nil)
    XCTAssertNil(download.destination(for: large, name: "a.zip"))
    XCTAssertEqual(ended, 1)
    guard case .failed(let name, _) = heard.first else { return XCTFail("nothing was told") }
    XCTAssertEqual(name, "a.zip")
  }

  func testADownloadThatEndsOverTheLimitIsRefusedAndRemoved() throws {
    var heard: [BrowserRequest] = []
    let download = BrowserDownload(limit: 10, report: { heard.append($0) }) { _ in }
    let unknown = URLResponse(
      url: URL(string: "https://a.dev/a.zip")!, mimeType: nil, expectedContentLength: -1,
      textEncodingName: nil)
    let file = try XCTUnwrap(download.destination(for: unknown, name: "a.zip"))
    try Data(count: 11).write(to: file)
    download.finished()
    guard case .failed("a.zip", _) = heard.first else { return XCTFail("the size went unseen") }
    XCTAssertEqual(heard.count, 1)
    XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
  }

  private func spin(until done: () -> Bool, line: UInt = #line) {
    let end = Date().addingTimeInterval(20)
    while !done() && Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
    XCTAssertTrue(done(), line: line)
  }

  func testADownloadOutlivesItsTabAndEndsWithLiquid() throws {
    let listener = try NWListener(using: .tcp, on: .any)
    var held: [NWConnection] = []
    let listening = expectation(description: "the server listens")
    listener.stateUpdateHandler = { if case .ready = $0 { listening.fulfill() } }
    listener.newConnectionHandler = { connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { _, _, _, _ in
        let head =
          "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: application/zip\r\n"
          + "content-disposition: attachment; filename=a.zip\r\ncontent-length: 4\r\n\r\nab"
        connection.send(content: Data(head.utf8), completion: .contentProcessed { _ in })
        held.append(connection)
      }
    }
    listener.start(queue: .main)
    defer { listener.cancel() }
    wait(for: [listening], timeout: 5)
    let port = try XCTUnwrap(listener.port?.rawValue)
    let address = try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/a.zip"))
    let folder = FileManager.default.temporaryDirectory.path
    func unfinished() throws -> Set<String> {
      Set(
        try FileManager.default.contentsOfDirectory(atPath: folder).filter {
          $0.hasPrefix("liquid-download-")
        })
    }
    let before = try unfinished()
    var heard: [BrowserRequest] = []
    let saved = expectation(description: "the download is told")
    func start() throws {
      let earlier = held.count
      let running = try unfinished()
      weak var gone: BrowserGuard?
      try autoreleasepool {
        let webView = WKWebView(frame: .zero)
        guardBrowser(webView) {
          heard.append($0)
          saved.fulfill()
        }
        gone = browserGuard(of: webView)
        try XCTUnwrap(gone).start(address)
        spin { held.count > earlier && (try? unfinished()) != running }
      }
      spin { gone == nil }
    }
    try start()
    held.last?.send(content: Data("cd".utf8), completion: .contentProcessed { _ in })
    wait(for: [saved], timeout: 20)
    guard case .downloaded(let file, "a.zip") = heard.first else {
      return XCTFail("the download ended with its tab")
    }
    XCTAssertEqual(try Data(contentsOf: file), Data("abcd".utf8))
    try FileManager.default.removeItem(at: file)
    try start()
    browserDownloads.drop()
    XCTAssertEqual(try unfinished(), before)
    XCTAssertEqual(heard.count, 1)
  }

  private func image(_ width: Int, _ height: Int, noise: Bool = false) throws -> CGImage {
    var generator = SystemRandomNumberGenerator()
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    if noise {
      for index in pixels.indices { pixels[index] = UInt8.random(in: 0...255, using: &generator) }
    }
    return try pixels.withUnsafeMutableBytes { bytes in
      let context = CGContext(
        data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: (noise ? CGImageAlphaInfo.noneSkipLast : .premultipliedLast).rawValue)
      return try XCTUnwrap(context?.makeImage())
    }
  }

  private func encoded(_ images: [CGImage], as type: UTType, orientation: Int = 1) throws
    -> Data
  {
    let data = NSMutableData()
    guard
      let destination = CGImageDestinationCreateWithData(
        data, type.identifier as CFString, images.count, nil)
    else { throw XCTSkip("This Mac cannot write \(type.identifier)") }
    let properties = [kCGImagePropertyOrientation: orientation] as CFDictionary
    for image in images { CGImageDestinationAddImage(destination, image, properties) }
    XCTAssertTrue(CGImageDestinationFinalize(destination))
    return data as Data
  }

  private func picture(_ width: Int, _ height: Int, as type: UTType, noise: Bool = false) throws
    -> Data
  { try encoded([image(width, height, noise: noise)], as: type) }

  private func check(
    _ fitted: FittedImage, is type: UTType, _ size: [Int], line: UInt = #line
  ) throws {
    let source = try XCTUnwrap(CGImageSourceCreateWithData(fitted.data as CFData, nil), line: line)
    let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil), line: line)
    XCTAssertEqual(fitted.type, type, line: line)
    XCTAssertEqual(CGImageSourceGetType(source) as String?, type.identifier, line: line)
    XCTAssertEqual([image.width, image.height], size, line: line)
  }

  func testLargeImagesAreFittedAndSmallOnesKept() throws {
    let limit = 10 * 1024 * 1024
    for type in [UTType.png, .jpeg] {
      let large = try picture(3000, 1500, as: type)
      let fitted = try XCTUnwrap(
        try fitImage(large, resize: true, maxEdge: 2000, maxBytes: limit))
      try check(fitted, is: type, [2000, 1000])
      XCTAssertNil(try fitImage(large, resize: false, maxEdge: 2000, maxBytes: limit))
      XCTAssertNil(
        try fitImage(
          picture(800, 400, as: type), resize: true, maxEdge: 2000, maxBytes: limit))
    }
  }

  func testAnImageOverTheByteLimitIsRecompressedOrRefused() throws {
    let noisy = try picture(1200, 1200, as: .png, noise: true)
    let fitted = try XCTUnwrap(
      try fitImage(noisy, resize: false, maxEdge: 2000, maxBytes: 1_500_000))
    try check(fitted, is: .jpeg, [1200, 1200])
    XCTAssertLessThanOrEqual(fitted.data.count, 1_500_000)
    XCTAssertThrowsError(try fitImage(noisy, resize: true, maxEdge: 2000, maxBytes: 100)) {
      XCTAssertEqual($0 as? ImageFitFailure, .tooLarge)
    }
    XCTAssertThrowsError(
      try fitImage(Data([1, 2, 3]), resize: true, maxEdge: 2000, maxBytes: 100)
    ) { XCTAssertEqual($0 as? ImageFitFailure, .unreadable) }
  }

  func testHeicPhotosBecomeJpeg() throws {
    let photo = try picture(2400, 1200, as: .heic)
    let fitted = try XCTUnwrap(
      try fitImage(photo, resize: true, maxEdge: 2000, maxBytes: 10 * 1024 * 1024))
    try check(fitted, is: .jpeg, [2000, 1000])
  }

  func testTheMainPictureOfAPhotoWithSeveralIsTheOneKept() throws {
    for (orientation, size) in [(1, [600, 200]), (6, [200, 600])] {
      var photo = try encoded(
        [image(400, 300), image(600, 200)], as: .heic, orientation: orientation)
      let item = try XCTUnwrap(photo.range(of: Data("pitm".utf8))).upperBound + 5
      let marked = (1...UInt8.max).first { id in
        photo[item] = id
        let source = CGImageSourceCreateWithData(photo as CFData, nil)
        return source.map(CGImageSourceGetPrimaryImageIndex) == 1
      }
      XCTAssertNotNil(marked)
      let fitted = try XCTUnwrap(
        try fitImage(photo, resize: false, maxEdge: 2000, maxBytes: 10 * 1024 * 1024))
      try check(fitted, is: .jpeg, size)
    }
  }

  func testAnImageWithTooManyPixelsIsNeverDecodedInFull() throws {
    let photo = try XCTUnwrap(
      try fitImage(
        picture(9000, 8000, as: .jpeg), resize: false, maxEdge: 2000, maxBytes: 100_000))
    let shown = try XCTUnwrap(
      CGImageSourceCreateWithData(photo.data as CFData, nil)
        .flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) })
    XCTAssertLessThanOrEqual(shown.width * shown.height, 64_000_000)
    let huge = try picture(8200, 8000, as: .png)
    XCTAssertNil(try fitImage(huge, resize: false, maxEdge: 2000, maxBytes: 10 * 1024 * 1024))
    XCTAssertThrowsError(try fitImage(huge, resize: false, maxEdge: 2000, maxBytes: 100)) {
      XCTAssertEqual($0 as? ImageFitFailure, .tooLarge)
    }
    XCTAssertThrowsError(try fitImage(huge, resize: true, maxEdge: 2000, maxBytes: 100)) {
      XCTAssertEqual($0 as? ImageFitFailure, .tooLarge)
    }
  }
}
