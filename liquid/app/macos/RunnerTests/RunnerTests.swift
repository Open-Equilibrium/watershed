import Cocoa
import FlutterMacOS
import ImageIO
import Network
import UniformTypeIdentifiers
import WebKit
import XCTest

@testable import Liquid

@objc(TestHost)
final class TestHost: NSObject {
  static let identity = "org.openequilibrium.liquid.tests"
  private(set) static var checked = false

  override init() {
    guard Bundle.main.bundleIdentifier == Self.identity, MainFlutterWindow.hostsTests else {
      fatalError(
        "These tests would use the data of this account's Liquid. Run the scheme Runner with LIQUID_TEST_IDENTITY=.tests.")
    }
    guard SecKeychainSetUserInteractionAllowed(false) == errSecSuccess else {
      fatalError("These tests could ask the person for the keychain.")
    }
    Self.checked = true
  }
}

class RunnerTests: XCTestCase {
  func testTheTestHostStartsNoEngineAndLoadsNoWorkspace() throws {
    XCTAssertTrue(TestHost.checked)
    XCTAssertEqual(Bundle.main.bundleIdentifier, TestHost.identity)
    let window = try XCTUnwrap((NSApp.delegate as? AppDelegate)?.mainFlutterWindow)
    XCTAssertNil(window.contentViewController)
    let loaded = (0..<_dyld_image_count()).compactMap { _dyld_get_image_name($0) }.map(String.init(cString:))
      .map { URL(fileURLWithPath: $0).lastPathComponent }
    XCTAssertTrue(loaded.contains("FlutterMacOS"))
    XCTAssertEqual(loaded.filter { ["App", "liquid_bridge", "libliquid_bridge.dylib"].contains($0) }, [])
  }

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

  func testBritishDictionaryChecksBritishSpelling() throws {
    let text = "The colour of the harbour is grey. The color of the harbor is gray."
    var hits: [[Any]]?
    spellingCall(FlutterMethodCall(methodName: "check", arguments: ["text": text, "language": "en_GB"])) {
      hits = $0 as? [[Any]]
    }
    spin { hits != nil }
    let words = try XCTUnwrap(hits).map { hit in
      (text as NSString).substring(with: NSMakeRange(hit[0] as! Int, (hit[1] as! Int) - (hit[0] as! Int)))
    }
    XCTAssertFalse(words.contains("colour"))
    XCTAssertTrue(words.contains("color"))
  }

  func testSpellingOffersPreferredDictionariesInOrder() {
    let available = ["fr", "en", "en_GB", "de"]
    XCTAssertEqual(spellingLanguages(available: available, spelling: ["de"],
                                     preferred: ["en-GB", "de-AT"]), ["de", "en_GB"])
    XCTAssertEqual(spellingLanguages(available: available, spelling: ["fr", "en", "de"],
                                     preferred: ["de-AT", "ja-JP"]), ["de"])
  }

  private func spin(until done: () -> Bool, line: UInt = #line) {
    let end = Date().addingTimeInterval(20)
    while !done() && Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
    XCTAssertTrue(done(), line: line)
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
          const drawn = async (source, refused = false) => {
            engine.draw({ source, colors, room: 600, density: 2, font: 'serif', mono: 'monospace', large: false });
            const { type, image, width, message } = await next();
            if (!image) return report(refused ? type : `${type} ${message}`);
            const picture = new Image();
            picture.src = `data:image/png;base64,${image}`;
            await picture.decode();
            const canvas = document.createElement('canvas');
            [canvas.width, canvas.height] = [picture.naturalWidth, picture.naturalHeight];
            const context = canvas.getContext('2d', { willReadFrequently: true });
            context.drawImage(picture, 0, 0);
            const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
            let dark = 0, inked = 0, darkest = 255;
            for (let at = 0; at < data.length; at += 4) {
              dark += data[at + 3] > 128 && data[at + 1] < 128;
              inked += data[at + 3] > 0;
              if (data[at + 3] > 128) darkest = Math.min(darkest, data[at + 1]);
            }
            const sized = canvas.width === Math.round(width * 2);
            const measured = `${canvas.width}x${canvas.height} for ${width}, ${dark} dark, ${inked} inked, darkest ${darkest}`;
            report(`${type} ${sized} ${dark > 100}${sized && dark > 100 ? '' : `: ${measured}`}`);
          };
          await drawn('flowchart LR\n A --> B');
          await drawn(`flowchart LR\n A["<img src='${away}a.png'>"] --> B\n click A "${away}c"\n ` +
            `style A fill:red\n C@{ img: "${away}b.png" }`);
          await drawn('no diagram', true);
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
      ["unpack", "image_size", "archive"],
      #"""
      const picture = await blank(30, 20);
      const huge = await blank(5000, 5000);
      report(toBase64(huge));
      const bytes = zipped([['../notes/a.txt', 'one'], ['b.txt', 'two'], ['c.png', picture], ['d.png', huge],
        ['e.png', picture.slice(0, 40)]]);
      const engine = startArchive({ name: 'a.zip', bytes }, tell);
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
    let huge = try XCTUnwrap(
      told.first.flatMap { Data(base64Encoded: $0) }.flatMap(NSBitmapImageRep.init))
    XCTAssertEqual(huge.pixelsWide, 5000)
    XCTAssertNotNil(huge.bitmapData)
    XCTAssertEqual(
      Array(told.dropFirst()),
      [
        "notes/a.txt 3, b.txt 3 of 5", "two", "true 30x20",
        "picture-unreadable undefinedxundefined", "picture-unreadable undefinedxundefined",
        "two undefinedxundefined",
      ])
  }

  func testAPictureLeftWhileItLoadedNeverReplacesTheNext() throws {
    let told = try sealedPage(
      ["unpack", "image_size", "archive"],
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

  func testAPreviewCountsEachPressOnItOnceAndOnlyForAFewSeconds() throws {
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 200), styleMask: [.titled],
      backing: .buffered, defer: false)
    let views = [0, 200].map {
      WKWebView(frame: NSRect(x: $0, y: 0, width: 200, height: 200))
    }
    for view in views { window.contentView?.addSubview(view) }
    let presses = PagePresses()
    presses.watch()
    func click(ago: TimeInterval = 0) throws {
      let event = NSEvent.mouseEvent(
        with: .leftMouseDown, location: NSPoint(x: 100, y: 100), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime - ago, windowNumber: window.windowNumber,
        context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
      NSApp.sendEvent(try XCTUnwrap(event))
    }
    try click()
    XCTAssertFalse(presses.took(views[1]))
    XCTAssertTrue(presses.took(views[0]))
    XCTAssertFalse(presses.took(views[0]))
    try click(ago: 6)
    XCTAssertFalse(presses.took(views[0]))

    window.makeFirstResponder(views[1])
    let key = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: .command,
      timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
      context: nil, characters: "c", charactersIgnoringModifiers: "c", isARepeat: false, keyCode: 8)
    NSApp.sendEvent(try XCTUnwrap(key))
    XCTAssertFalse(presses.took(views[0]))
    XCTAssertTrue(presses.took(views[1]))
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

  func testAnHtmlRenderReachesHttpOnlyOnThisComputer() throws {
    let listener = try NWListener(using: .tcp, on: .any)
    var asked: Set<String> = []
    listener.newConnectionHandler = { connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
        let text = String(decoding: data ?? Data(), as: UTF8.self)
        if text.hasPrefix("GET ") { asked.insert(String(text.split(separator: " ")[1])) }
        connection.cancel()
      }
    }
    listener.start(queue: .main)
    defer { listener.cancel() }
    spin(until: { listener.port.map { $0.rawValue != 0 } ?? false })
    let port = try XCTUnwrap(listener.port).rawValue
    let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 200, height: 200))
    var ready = false
    keepEncrypted(view) {
      XCTAssertNil($0)
      ready = true
    }
    spin(until: { ready })
    view.loadHTMLString("<title>Render</title>", baseURL: nil)
    spin(until: { view.title == "Render" })
    for (path, host) in [
      ("a", "localhost"), ("b", "127.0.0.1"), ("c", "a.localhost"), ("d", "localhost:1@a.localhost"),
    ] {
      var over = false
      view.callAsyncJavaScript(
        """
        const picture = new Image()
        return new Promise((over) => {
          picture.onload = picture.onerror = () => over(true)
          picture.src = url
        })
        """, arguments: ["url": "http://\(host):\(port)/\(path)"], in: nil, in: .page
      ) { _ in over = true }
      spin(until: { over })
    }
    XCTAssertEqual(asked, ["/a", "/b"])
  }

  func testWhatTheOldBrowserKeptIsRemovedOnce() throws {
    let suite = "\(TestHost.identity).old-browser"
    let marks = try XCTUnwrap(UserDefaults(suiteName: suite))
    marks.removePersistentDomain(forName: suite)
    defer { marks.removePersistentDomain(forName: suite) }
    let secret = "stand-in-\(UUID().uuidString.lowercased())"
    let library = try XCTUnwrap(
      FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask).first)
    let kept = {
      ["WebKit", "Caches", "HTTPStorages", "Cookies"].flatMap { folder -> [String] in
        let root = library.appendingPathComponent(folder)
        let own = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
        return own.filter { $0.hasPrefix(TestHost.identity) }.flatMap { name -> [String] in
          let top = root.appendingPathComponent(name)
          let inside = FileManager.default.enumerator(at: top, includingPropertiesForKeys: nil)
          return ([top] + (inside?.compactMap { $0 as? URL } ?? [])).filter { file in
            guard let data = try? Data(contentsOf: file) else { return false }
            return [String.Encoding.utf8, .utf16LittleEndian].contains {
              data.range(of: secret.data(using: $0)!) != nil
            }
          }.map(\.path)
        }
      }
    }
    let fill = { (store: WKWebsiteDataStore) in
      let configuration = WKWebViewConfiguration()
      configuration.websiteDataStore = store
      let view = WKWebView(frame: .zero, configuration: configuration)
      view.loadHTMLString(
        """
        <script>
          document.cookie = 'signed-in=\(secret); max-age=99999';
          localStorage.setItem('kept', '\(secret)');
          indexedDB.open('\(secret)').onsuccess = () => { document.title = 'kept' };
        </script>
        """, baseURL: URL(string: "https://\(secret).example/"))
      self.spin(until: { view.title == "kept" })
      endPage(view) { [] }
    }
    var profile: UUID?
    fill(.default())
    if #available(macOS 14, *) {
      let id = UUID()
      profile = id
      fill(WKWebsiteDataStore(forIdentifier: id))
    }
    spin(until: { kept().contains { $0.contains(profile?.uuidString.lowercased() ?? "/Default/") } })
    let remove = {
      var done = false
      Task {
        await removeOldBrowserData(marks: marks)
        done = true
      }
      self.spin(until: { done })
    }
    remove()
    spin(until: { kept().isEmpty })
    XCTAssertEqual(kept(), [])
    XCTAssertTrue(marks.bool(forKey: "oldBrowserDataRemoved"))
    fill(.default())
    remove()
    var cookies: [HTTPCookie]?
    WKWebsiteDataStore.default().httpCookieStore.getAllCookies { cookies = $0 }
    spin(until: { cookies != nil })
    XCTAssertEqual(cookies?.map(\.value), [secret])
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

  func testCopiedCellsComeBackBesideTheirText() {
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    XCTAssertTrue(writeClipboard(["text": "Aster\t10", "cells": "own"], to: board))
    let read = clipboardFlavors(board)
    XCTAssertEqual(read["cells"] as? String, "own")
    XCTAssertEqual(read["text"] as? String, "Aster\t10")
  }

  func testTheLiquidKeyGoesOnceAlsoFromAHelperThatRunsOrCrashed() {
    let capsLock: UInt64 = 0x7_0000_0039
    let f18: UInt64 = 0x7_0000_006D
    let escape: UInt64 = 0x7_0000_0029
    func entry(_ from: UInt64, _ to: UInt64) -> [String: Any] {
      [
        "HIDKeyboardModifierMappingSrc": NSNumber(value: from),
        "HIDKeyboardModifierMappingDst": NSNumber(value: to),
      ]
    }
    let liquidKey = entry(capsLock, f18)
    let others = [entry(escape, capsLock), entry(f18, escape)]
    struct Refused: Error {}
    for (helper, stops, refused) in [
      ("runs", true, false), ("crashed", true, false), ("hangs", false, false), ("runs", true, true),
    ] {
      var keyboards = [others + [liquidKey], [liquidKey], [entry(capsLock, escape)]]
      var (registered, running, writes, waits) = (true, helper != "crashed", 0, 0)
      func start() {
        removeLiquidKey(
          registered: registered, running: { running },
          unregister: {
            if running { keyboards[1] = [liquidKey] }
            if refused { throw Refused() }
            registered = false
          }, stop: { if stops { running = false } },
          giveBack: {
            giveCapsLockBack(on: Array(keyboards.indices), read: { keyboards[$0] }) {
              keyboards[$0] = $1
              writes += 1
            }
          }, wait: { waits += 1 })
      }
      start()
      XCTAssertEqual(
        keyboards as NSArray, [others, [], [entry(capsLock, escape)]] as NSArray, helper)
      XCTAssertEqual(registered, refused, helper)
      XCTAssertEqual(waits, stops ? 0 : 50, helper)
      running = false
      keyboards[1] = [liquidKey]
      let before = writes
      start()
      XCTAssertEqual(writes, before + (refused ? 1 : 0), "\(helper): a person's own mapping stays")
    }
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
