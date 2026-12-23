'use strict';
const PAGE_TAGS = new Set(
  ('p h1 h2 h3 h4 h5 h6 span strong em u s ul ol li table tbody tr td br hr sub sup img ruby rt').split(' '),
);
const PAGE_ATTRIBUTES = new Set(
  ('src alt colspan rowspan start value type data-odf-whitespace data-odf-normal-weight data-odf-normal-style ' +
    'data-odf-unmarked data-odf-prefix data-odf-suffix data-odf-format data-rtf-whitespace').split(' '),
);
const PAGE_PICTURE = /^data:image\/(?:png|jpeg|gif|webp);base64,[a-z\d+/]*={0,2}$/i;

function safePage(html) {
  const page = new DOMParser().parseFromString(html, 'text/html');
  for (const element of [...page.body.querySelectorAll('*')]) {
    if (!PAGE_TAGS.has(element.localName) || (element.localName === 'img' && !PAGE_PICTURE.test(element.getAttribute('src') ?? ''))) {
      element.remove();
      continue;
    }
    for (const { name } of [...element.attributes]) if (!PAGE_ATTRIBUTES.has(name)) element.removeAttribute(name);
  }
  return page.body.childNodes;
}

function startDocument({ kind, bytes, name, look }, tell) {
  let opened = null;
  let shown = null;
  let zoom = 1;
  let colors = look;

  const open = (password) => {
    try {
      opened = kind === 'rtf' ? openRichText(bytes) : openDocument(bytes, kind, password);
    } catch (cause) {
      const lock = cause.code === 'password-required' || cause.code === 'password-incorrect';
      tell(lock ? { type: 'password', incorrect: cause.code === 'password-incorrect' } : { type: 'failed', code: cause.code ?? 'parse-failed' });
      return;
    }
    bytes = null;
    if (opened.type === 'sheets') {
      tell(opened);
      return;
    }
    tell({ type: 'document', navigation: opened.navigation, titles: opened.pages.map(({ title }) => title) });
    show(0);
  };

  const paint = () => {
    const root = shown.contentDocument.documentElement;
    root.style.colorScheme = colors.dark ? 'dark' : 'light';
    root.style.fontSize = `${15 * zoom}px`;
    root.style.setProperty('--measure', `${860 * zoom}px`);
    for (const part of ['surface', 'card', 'text', 'border']) root.style.setProperty(`--${part}`, colors[part]);
  };

  function show(index) {
    const frame = document.createElement('iframe');
    frame.setAttribute('sandbox', 'allow-same-origin');
    frame.title = opened.pages[index].title ? `${name}: ${opened.pages[index].title}` : name;
    frame.srcdoc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><style>${PAGE_STYLE}</style></head><body></body></html>`;
    frame.onload = () => {
      frame.onload = null;
      if (shown !== frame) return;
      frame.contentDocument.body.append(...safePage(opened.pages[index].html));
      paint();
      tell({ type: 'page', index });
    };
    shown = frame;
    document.body.replaceChildren(frame);
  }

  setTimeout(() => open(null));
  return {
    open,
    show,
    follow: () => {},
    dress: (next) => {
      colors = next;
      if (shown?.contentDocument?.body) paint();
    },
    zoom: (value) => {
      zoom = value;
      if (shown?.contentDocument?.body) paint();
    },
  };
}

const PAGE_STYLE = `
html{background:var(--surface);color:var(--text);line-height:1.65;font-family:system-ui,sans-serif}
body{box-sizing:border-box;margin:20px auto;padding:32px;width:calc(100% - 40px);max-width:var(--measure);min-height:calc(100vh - 40px);display:flow-root;background:var(--card);overflow-wrap:anywhere}
h1,h2,h3{line-height:1.25}
img{max-width:100%;height:auto}
table{border-collapse:collapse;min-width:100%;max-width:100%}
td{border:1px solid var(--border);padding:6px 12px;text-align:left}
tr:nth-child(even){background:var(--surface)}
span[data-odf-whitespace],p[data-rtf-whitespace]{white-space:pre-wrap}
[data-odf-normal-weight]{font-weight:400}
[data-odf-normal-style]{font-style:normal}
ul[data-odf-unmarked]>li{list-style:none}
li[data-odf-suffix]::marker{content:attr(data-odf-prefix) counter(list-item,var(--odf-counter,decimal)) attr(data-odf-suffix) " "}
li[data-odf-format=a]{--odf-counter:lower-alpha}
li[data-odf-format=A]{--odf-counter:upper-alpha}
li[data-odf-format=i]{--odf-counter:lower-roman}
li[data-odf-format=I]{--odf-counter:upper-roman}
*{scrollbar-width:thin}
@media(max-width:420px){body{padding:20px;width:calc(100% - 24px);margin:12px auto}}
`;
