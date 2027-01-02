const HAND = globalThis.__liquid_file;
const MOST_FILES = 100;
const PRESS_ONLY = "only a person's press opens a file field; put the <input type=\"file\"> in a <label> that looks like your button";
const CHOICE_ONLY = "only a person chooses the files of a file field; code can only clear it with value = \"\"";
let making = false;

const isFile = (node) => node.type === "input" && kindOf(node) === "file";

class File {
  #given;
  constructor(given) {
    if (!making) throw new Error('an App makes no files; it gets them from <input type="file">');
    this.#given = given;
  }
  static same(one, other) { return one.#given.source === other.#given.source; }
  get name() { return this.#given.name; }
  get size() { return this.#given.size; }
  get type() { return this.#given.type; }
  get lastModified() { return this.#given.modified; }
  get [Symbol.toStringTag]() { return "File"; }
  text() { return contentOf(this.#given, true); }
  arrayBuffer() { return contentOf(this.#given, false); }
  async bytes() { return new Uint8Array(await this.arrayBuffer()); }
}
for (const name of ["slice", "stream"]) {
  File.prototype[name] = () => { throw new Error(`a file of an App has no ${name}(); use text(), bytes() or arrayBuffer()`); };
}
globalThis.File = File;

class FileList {
  constructor(files) {
    files.forEach((file, at) => { this[at] = file; });
    Object.defineProperty(this, "length", { value: files.length });
    Object.freeze(this);
  }
  item(at) { return this[at] ?? null; }
  *[Symbol.iterator]() { for (let at = 0; at < this.length; at++) yield this[at]; }
}

const NO_FILES = new FileList([]);

function made(files) {
  making = true;
  try { return files.map((given) => new File(given)); } finally { making = false; }
}

const nameless = () => made([{ id: null, name: "", size: 0, type: "application/octet-stream", modified: Date.now() }]);
const shownFiles = ({ files }) => files.length > 1 ? `${files.length} files` : files[0]?.name ?? "";
const pathOf = ({ files }) => files.length > 0 ? `C:\\fakepath\\${files[0].name}` : "";

function contentOf({ id }, text) {
  if (id === null) return Promise.resolve(text ? "" : new ArrayBuffer(0));
  return new Promise((give, refuse) => view.reads.push({ turn: ++view.readings, id, text, give, refuse }));
}

const wantedRead = () => view.reads.length > 0 ? [view.reads[0].turn, view.reads[0].id, 0] : null;

function received(fine) {
  const read = view.reads.shift();
  if (fine) return read.give(HAND(read.text));
  const error = new Error("the chosen file cannot be read; it was changed, moved or is too large. Ask the person to choose it again");
  error.name = "NotReadableError";
  read.refuse(error);
}

function openFiles(node) {
  if (view.coded) throw new Error(PRESS_ONLY);
  ask(node, "choose", Boolean(node.props.multiple), `${node.props.accept ?? ""}`);
}

function setFiles(node, value) {
  if (value !== "") throw new Error(CHOICE_ONLY);
  node.own.files = NO_FILES;
  view.stale = true;
}

function picked({ field, files }) {
  const node = view.order.find((other) => other.id === field && isFile(other));
  if (!node) return;
  const { own } = node;
  const next = made(files.slice(0, MOST_FILES));
  const same = next.length === own.files.length && next.every((file, at) => File.same(file, own.files[at]));
  if (next.length === 0 || same) return void emit("onCancel", node);
  Object.assign(own, { files: new FileList(next), dirty: Symbol() });
  view.stale = true;
  if (controls(node, "value")) view.restore.add(node);
  emit("onInput", node);
  emit("onChange", node);
}
