'use strict';
const SECTOR = 512;
const MAX_FETCHED = 128 * 1024 * 1024;
const MAX_STORED_RUN = 64 * 1024 * 1024;
const MAX_TREE = 128 * 1024 * 1024;
const MAX_BLOCK_MAP = 16 * 1024 * 1024;
const MAX_REQUEST = 16 * 1024 * 1024;
const MAX_KEPT = 96 * 1024 * 1024;
const MAX_OVERFLOW = 100000;
const MAX_DISK_ENTRIES = 100000;
const MAX_DISK_PATH = 4096;
const MAX_LINK = 1024;
const RUN_ZERO = 0;
const RUN_RAW = 1;
const RUN_FREE = 2;
const RUN_COMMENT = 0x7ffffffe;
const RUN_ADC = 0x80000004;
const RUN_ZLIB = 0x80000005;
const RUN_END = 0xffffffff;
const ROOT_FOLDER = 2;
const EXTENTS_FILE = 3;
const CATALOG_FILE = 4;
const MAC_EPOCH = 2082844800;
const COMPRESSED_FILE = 0x20;
const PRIVATE_FILES = '\0\0\0\0HFS+ Private Data';
const HIDDEN = new Set([PRIVATE_FILES, '.HFS+ Private Directory Data\r', '.journal', '.journal_info_block']);

const harmed = () => refuse('disk-image-damaged');
const letters = (bytes, at, length) => String.fromCharCode(...bytes.subarray(at, at + length));

function large(view, at) {
  const value = view.getBigUint64(at);
  return value > BigInt(Number.MAX_SAFE_INTEGER) ? harmed() : Number(value);
}

function boundedSource(size, fetch) {
  let fetched = 0;
  return {
    size,
    read: async (offset, length) => {
      if (offset < 0 || length < 0 || offset + length > size) harmed();
      if (length === 0) return new Uint8Array(0);
      if (fetched + length > MAX_FETCHED) refuse('disk-image-too-large');
      fetched += length;
      const bytes = await fetch(offset, length);
      return bytes.length === length ? bytes : refuse('file-load-failed');
    },
  };
}

function unpackAdc(input, length) {
  const output = new Uint8Array(length);
  let at = 0;
  let written = 0;
  while (at < input.length && written < length) {
    const byte = input[at];
    if (byte & 0x80) {
      const count = (byte & 0x7f) + 1;
      if (at + 1 + count > input.length || written + count > length) harmed();
      output.set(input.subarray(at + 1, at + 1 + count), written);
      at += count + 1;
      written += count;
      continue;
    }
    const long = (byte & 0x40) !== 0;
    if (at + (long ? 2 : 1) >= input.length) harmed();
    const count = long ? (byte & 0x3f) + 4 : ((byte & 0x3c) >> 2) + 3;
    const distance = long ? ((input[at + 1] << 8) | input[at + 2]) + 1 : (((byte & 3) << 8) | input[at + 1]) + 1;
    at += long ? 3 : 2;
    if (distance > written || written + count > length) harmed();
    for (let step = 0; step < count; step++) output[written + step] = output[written - distance + step];
    written += count;
  }
  return written === length ? output : harmed();
}

function unpackRun(run, input) {
  if (run.type === RUN_RAW) return input.length === run.length ? input.slice() : harmed();
  if (run.type === RUN_ADC) return unpackAdc(input, run.length);
  try {
    const { bytes } = inflate(input, 2, run.length);
    return bytes.length === run.length ? bytes : harmed();
  } catch {
    return harmed();
  }
}

function blockRuns(table, dataStart) {
  const view = viewOf(table);
  if (table.length < 204 || letters(table, 0, 4) !== 'mish') harmed();
  const base = dataStart + large(view, 24);
  const count = view.getUint32(200);
  if (204 + count * 40 > table.length) harmed();
  const runs = [];
  for (let index = 0; index < count; index++) {
    const at = 204 + index * 40;
    const type = view.getUint32(at);
    if (type === RUN_END) break;
    const length = large(view, at + 16) * SECTOR;
    if (type === RUN_COMMENT || length === 0) continue;
    if (length > MAX_STORED_RUN && type !== RUN_ZERO && type !== RUN_FREE) harmed();
    runs.push({ type, length, start: large(view, at + 8) * SECTOR, from: base + large(view, at + 24), packed: large(view, at + 32) });
  }
  runs.sort((a, b) => a.start - b.start);
  for (let index = 1; index < runs.length; index++)
    if (runs[index].start < runs[index - 1].start + runs[index - 1].length) harmed();
  return runs;
}

const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" };

const plainText = (text) => text.replace(/&(amp|lt|gt|quot|apos);/g, (_, name) => ENTITIES[name]);

function partitionsOf(map, dataStart) {
  const key = map.indexOf('<key>blkx</key>');
  const start = map.indexOf('<array>', key);
  const end = map.indexOf('</array>', start);
  if (key < 0 || start < 0 || end < 0) harmed();
  const partitions = [];
  for (let at = map.indexOf('<dict>', start); at >= 0 && at < end;) {
    const close = map.indexOf('</dict>', at);
    if (close < 0 || close > end) harmed();
    const entry = map.slice(at + 6, close);
    at = map.indexOf('<dict>', close);
    const data = /<key>Data<\/key>\s*<data>([^<]*)<\/data>/.exec(entry)?.[1];
    if (data === undefined) continue;
    let table;
    try {
      table = Uint8Array.from(atob(data.replace(/\s+/g, '')), (letter) => letter.charCodeAt(0));
    } catch {
      harmed();
    }
    const name = /<key>(?:CFName|Name)<\/key>\s*<string>([^<]*)<\/string>/.exec(entry)?.[1] ?? '';
    partitions.push({ name: plainText(name), runs: blockRuns(table, dataStart) });
  }
  return partitions.length === 0 ? harmed() : partitions;
}

function partitionReader(source, runs) {
  const kept = new Map();
  let held = 0;
  const last = runs.at(-1);
  const size = last ? last.start + last.length : 0;
  const keep = (run, bytes) => {
    kept.set(run, bytes);
    held += bytes.length;
    for (const [other, old] of kept) {
      if (held <= MAX_KEPT) break;
      if (other === run) continue;
      kept.delete(other);
      held -= old.length;
    }
  };
  const load = async (missing, into) => {
    const groups = [];
    for (const run of missing.sort((a, b) => a.from - b.from)) {
      if (![RUN_RAW, RUN_ZLIB, RUN_ADC].includes(run.type)) refuse('disk-image-compression-unsupported');
      const group = groups.at(-1);
      const before = group?.at(-1);
      if (before && before.from + before.packed === run.from && run.from + run.packed - group[0].from <= MAX_REQUEST) group.push(run);
      else groups.push([run]);
    }
    for (const group of groups) {
      const start = group[0].from;
      const bytes = await source.read(start, group.at(-1).from + group.at(-1).packed - start);
      for (const run of group) {
        const unpacked = unpackRun(run, bytes.subarray(run.from - start, run.from - start + run.packed));
        into.set(run, unpacked);
        keep(run, unpacked);
      }
    }
  };
  return {
    size,
    read: async (offset, length) => {
      if (offset < 0 || length < 0 || offset + length > size) harmed();
      const end = offset + length;
      const wanted = runs.filter((run) => run.start < end && run.start + run.length > offset && run.type !== RUN_ZERO && run.type !== RUN_FREE);
      const parts = new Map(wanted.filter((run) => kept.has(run)).map((run) => [run, kept.get(run)]));
      await load(wanted.filter((run) => !parts.has(run)), parts);
      const output = new Uint8Array(length);
      for (const [run, bytes] of parts) {
        const from = Math.max(offset, run.start);
        output.set(bytes.subarray(from - run.start, Math.min(end, run.start + run.length) - run.start), from - offset);
      }
      return output;
    },
  };
}

function forkAt(view, at) {
  const extents = [];
  for (let index = 0; index < 8; index++) {
    const count = view.getUint32(at + 20 + index * 8);
    if (count === 0) break;
    extents.push({ start: view.getUint32(at + 16 + index * 8), count });
  }
  return { size: large(view, at), blocks: view.getUint32(at + 12), extents };
}

async function openVolume(disk) {
  const header = await disk.read(1024, SECTOR);
  if (!['H+', 'HX'].includes(letters(header, 0, 2))) return null;
  const view = viewOf(header);
  const block = view.getUint32(40);
  if (block < 512 || block > 1 << 20 || (block & (block - 1)) !== 0) harmed();
  const overflow = new Map();
  const readFork = async (file, fork) => {
    const extents = [...fork.extents];
    if (extents.reduce((sum, { count }) => sum + count, 0) < fork.blocks) extents.push(...(overflow.get(file) ?? []));
    const output = new Uint8Array(fork.size);
    let written = 0;
    for (const { start, count } of extents) {
      if (written >= fork.size) break;
      const take = Math.min(count * block, fork.size - written);
      output.set(await disk.read(start * block, take), written);
      written += take;
    }
    return written < fork.size ? harmed() : output;
  };
  const walk = async (file, fork, visit) => {
    if (fork.size > MAX_TREE) refuse('disk-image-too-large');
    const tree = await readFork(file, fork);
    if (tree.length < 40) harmed();
    const head = viewOf(tree);
    const size = head.getUint16(32);
    if (size < 512 || size > 32768 || tree.length < size) harmed();
    const nodes = Math.min(head.getUint32(36), Math.floor(tree.length / size));
    const seen = new Set();
    for (let next = head.getUint32(24); next !== 0;) {
      if (seen.has(next) || next >= nodes) harmed();
      seen.add(next);
      const node = tree.subarray(next * size, (next + 1) * size);
      const fields = viewOf(node);
      const records = fields.getUint16(10);
      if (fields.getInt8(8) !== -1 || records * 2 + 14 > size) harmed();
      for (let index = 1; index <= records; index++) {
        const offset = fields.getUint16(size - 2 * index);
        if (offset < 14 || offset >= size - 2 * records) harmed();
        visit(node.subarray(offset), viewOf(node.subarray(offset)));
      }
      next = fields.getUint32(0);
    }
  };
  let spilled = 0;
  const extentsFork = forkAt(view, 192);
  if (extentsFork.size > 0)
    await walk(EXTENTS_FILE, extentsFork, (record, fields) => {
      if (record.length < 76 || fields.getUint16(0) !== 10 || record[2] !== 0) return;
      const file = fields.getUint32(4);
      const extents = overflow.get(file) ?? [];
      for (let at = 12; at < 76; at += 8) {
        const count = fields.getUint32(at + 4);
        if (count === 0) break;
        if (++spilled > MAX_OVERFLOW) harmed();
        extents.push({ start: fields.getUint32(at), count });
      }
      overflow.set(file, extents);
    });
  return { readFork, walk, catalog: forkAt(view, 272) };
}

const macDate = (seconds) => (seconds === 0 ? null : new Date((seconds - MAC_EPOCH) * 1000).toISOString());

async function listVolume({ readFork, walk, catalog }) {
  const folders = new Map();
  const files = [];
  let volume = '';
  let records = 0;
  await walk(CATALOG_FILE, catalog, (record, fields) => {
    if (++records > MAX_DISK_ENTRIES * 2) refuse('disk-image-too-many-entries');
    if (record.length < 10) harmed();
    const key = fields.getUint16(0);
    const nameLength = fields.getUint16(6);
    const data = 2 + key;
    if (key < 6 || 8 + nameLength * 2 > data || data + 2 > record.length) harmed();
    const parent = fields.getUint32(2);
    let name = '';
    for (let at = 0; at < nameLength; at++) name += String.fromCharCode(fields.getUint16(8 + at * 2));
    name = name.normalize('NFC');
    const type = fields.getInt16(data);
    if (type === 1) {
      if (data + 88 > record.length) harmed();
      const id = fields.getUint32(data + 8);
      if (id === ROOT_FOLDER) volume = name;
      folders.set(id, { parent, name, modified: macDate(fields.getUint32(data + 16)) });
    } else if (type === 2) {
      if (data + 248 > record.length) harmed();
      files.push({
        parent,
        name,
        id: fields.getUint32(data + 8),
        modified: macDate(fields.getUint32(data + 16)),
        compressed: (record[data + 41] & COMPRESSED_FILE) !== 0,
        inode: fields.getUint32(data + 44),
        kind: letters(record, data + 48, 8),
        fork: forkAt(fields, data + 88),
      });
    }
  });

  const hidden = ({ parent, name }) => parent === ROOT_FOLDER && HIDDEN.has(name);
  const paths = new Map([[ROOT_FOLDER, '']]);
  const pathOf = (id) => {
    const above = [];
    while (!paths.has(id)) {
      const folder = folders.get(id);
      if (!folder || above.length > 512 || hidden(folder)) {
        paths.set(id, null);
        break;
      }
      above.push([id, folder]);
      id = folder.parent;
    }
    for (const [below, { name }] of above.reverse()) {
      const parent = paths.get(id);
      const path = parent === null ? null : parent ? `${parent}/${name}` : name;
      paths.set(below, path !== null && path.length <= MAX_DISK_PATH ? path : null);
      id = below;
    }
    return paths.get(id);
  };
  const vault = [...folders].find(([, { parent, name }]) => parent === ROOT_FOLDER && name === PRIVATE_FILES)?.[0];
  const inodes = new Map(files.filter(({ parent }) => parent === vault).map((file) => [file.name, file]));
  const entries = [];
  for (const [id, { modified }] of folders) {
    const path = id === ROOT_FOLDER ? null : pathOf(id);
    if (path) entries.push({ path, size: 0, directory: true, modified });
  }
  for (const file of files) {
    const parent = hidden(file) ? null : pathOf(file.parent);
    if (parent === null) continue;
    const { id, compressed, fork, kind } = (file.kind === 'hlnkhfs+' && inodes.get(`iNode${file.inode}`)) || file;
    const entry = {
      path: parent ? `${parent}/${file.name}` : file.name,
      size: fork.size,
      directory: false,
      modified: file.modified,
      read: async () => {
        if (compressed) refuse('disk-image-entry-compressed');
        if (fork.size > MAX_ENTRY_BYTES) refuse('archive-entry-too-large');
        return readFork(id, fork);
      },
    };
    if (parent === '' && kind === 'slnkrhap' && fork.size > 0 && fork.size <= MAX_LINK) entry.link = lossy(await readFork(id, fork));
    entries.push(entry);
  }
  if (entries.length > MAX_DISK_ENTRIES) refuse('disk-image-too-many-entries');
  return entries.length === 0 ? null : { volume, entries };
}

async function readDiskImage(source) {
  const trailer = await source.read(source.size - SECTOR, SECTOR);
  if (letters(trailer, 0, 4) !== 'koly') {
    const head = letters(await source.read(0, 8), 0, 8);
    refuse(['encrcdsa', 'cdsaencr'].includes(head) ? 'disk-image-encrypted' : 'disk-image-unsupported');
  }
  const view = viewOf(trailer);
  const length = large(view, 224);
  if (length === 0) refuse('disk-image-unsupported');
  if (length > MAX_BLOCK_MAP) refuse('archive-metadata-too-large');
  const map = lossy(await source.read(large(view, 216), length));
  const failures = [];
  let apfs = false;
  let empty = false;
  for (const { name, runs } of partitionsOf(map, large(view, 24))) {
    const type = /\(([^():]+):\s*-?\d+\)\s*$/.exec(name)?.[1] ?? '';
    if (/Apple_APFS/i.test(type)) apfs = true;
    if (/Apple_APFS|\b(?:MBR|GPT|DDM)\b|Apple_Free|Apple_partition_map|Driver|Patches/i.test(type)) continue;
    const disk = partitionReader(source, runs);
    if (disk.size < 1536) continue;
    try {
      const opened = await openVolume(disk);
      if (opened) {
        const listed = await listVolume(opened);
        if (listed) return listed;
        empty = true;
      } else if (letters(await disk.read(0, 64), 32, 4) === 'NXSB') apfs = true;
    } catch (cause) {
      failures.push(cause);
    }
  }
  if (failures.length > 0) throw failures[0];
  return refuse(empty ? 'archive-empty' : apfs ? 'disk-image-apfs' : 'disk-image-unsupported');
}
