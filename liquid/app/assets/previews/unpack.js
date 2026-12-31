'use strict';
const MAX_ENTRIES = 2048;
const MAX_STRAY = 1024;
const MAX_ENTRY_BYTES = 10 * 1024 * 1024;
const MAX_EXPANDED_BYTES = 50 * 1024 * 1024;
const MAX_RATIO = 200;
const MAX_PATH = 1024;
const MAX_TAR_METADATA = 64 * 1024;
const MAX_GZIP_MEMBERS = 4096;

class Refusal extends Error {
  constructor(code) {
    super(code);
    this.code = code;
  }
}

const refuse = (code) => {
  throw new Refusal(code);
};

const expandedLimit = (packed, limit) => Math.min(limit, Math.max(1, packed) * MAX_RATIO);

const CRC_TABLE = Uint32Array.from({ length: 256 }, (_, value) => {
  for (let bit = 0; bit < 8; bit++) value = value & 1 ? (value >>> 1) ^ 0xedb88320 : value >>> 1;
  return value;
});

const joined = (...parts) => {
  const bytes = new Uint8Array(parts.reduce((length, part) => length + part.length, 0));
  let at = 0;
  for (const part of parts) {
    bytes.set(part, at);
    at += part.length;
  }
  return bytes;
};

function crc32(bytes) {
  let crc = 0xffffffff;
  for (let at = 0; at < bytes.length; at++) crc = CRC_TABLE[(crc ^ bytes[at]) & 255] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

const LENGTH_BASE = [
  3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163,
  195, 227, 258,
];
const LENGTH_EXTRA = [
  0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE = [
  1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049,
  3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA = [
  0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
const CODE_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

function codeTable(lengths) {
  const counts = new Uint16Array(16);
  let longest = 0;
  for (const length of lengths) {
    counts[length]++;
    if (length > longest) longest = length;
  }
  if (longest === 0) return { bits: 1, codes: new Uint16Array(2) };
  counts[0] = 0;
  const next = new Uint16Array(16);
  let code = 0;
  let left = 1;
  for (let length = 1; length <= 15; length++) {
    left = left * 2 - counts[length];
    if (left < 0) refuse('damaged');
    code = (code + counts[length - 1]) << 1;
    next[length] = code;
  }
  if (left > 0 && longest !== 1) refuse('damaged');
  const codes = new Uint16Array(1 << longest);
  for (let symbol = 0; symbol < lengths.length; symbol++) {
    const length = lengths[symbol];
    if (length === 0) continue;
    let reversed = 0;
    for (let bits = next[length]++, bit = 0; bit < length; bit++, bits >>= 1)
      reversed = (reversed << 1) | (bits & 1);
    for (let at = reversed; at < codes.length; at += 1 << length) codes[at] = (symbol << 4) | length;
  }
  return { bits: longest, codes };
}

const FIXED_LITERALS = codeTable(
  Array.from({ length: 288 }, (_, symbol) => (symbol < 144 ? 8 : symbol < 256 ? 9 : symbol < 280 ? 7 : 8)),
);
const FIXED_DISTANCES = codeTable(new Array(32).fill(5));

function inflate(input, start, limit) {
  let at = start;
  let hold = 0;
  let held = 0;
  let output = new Uint8Array(Math.min(limit, Math.max(1024, (input.length - start) * 4)));
  let length = 0;

  const need = (count) => {
    while (held < count) {
      if (at >= input.length) refuse('damaged');
      hold |= input[at++] << held;
      held += 8;
    }
  };
  const take = (count) => {
    if (count === 0) return 0;
    need(count);
    const value = hold & ((1 << count) - 1);
    hold >>>= count;
    held -= count;
    return value;
  };
  const symbol = ({ bits, codes }) => {
    while (held < bits && at < input.length) {
      hold |= input[at++] << held;
      held += 8;
    }
    const found = codes[hold & ((1 << bits) - 1)];
    const used = found & 15;
    if (used === 0 || used > held) refuse('damaged');
    hold >>>= used;
    held -= used;
    return found >>> 4;
  };
  const room = (count) => {
    if (length + count > limit) refuse('archive-expanded-too-large');
    if (length + count <= output.length) return;
    const grown = new Uint8Array(Math.min(limit, Math.max(length + count, output.length * 2)));
    grown.set(output.subarray(0, length));
    output = grown;
  };

  for (let last = 0; !last;) {
    last = take(1);
    const type = take(2);
    if (type === 3) refuse('damaged');
    if (type === 0) {
      at -= held >> 3;
      hold = held = 0;
      if (at + 4 > input.length) refuse('damaged');
      const count = input[at] | (input[at + 1] << 8);
      if ((count ^ 0xffff) !== (input[at + 2] | (input[at + 3] << 8))) refuse('damaged');
      at += 4;
      if (at + count > input.length) refuse('damaged');
      room(count);
      output.set(input.subarray(at, at + count), length);
      at += count;
      length += count;
      continue;
    }
    let literals = FIXED_LITERALS;
    let distances = FIXED_DISTANCES;
    if (type === 2) {
      const literalCount = take(5) + 257;
      const distanceCount = take(5) + 1;
      const codeCount = take(4) + 4;
      if (literalCount > 286 || distanceCount > 30) refuse('damaged');
      const order = new Uint8Array(19);
      for (let index = 0; index < codeCount; index++) order[CODE_ORDER[index]] = take(3);
      const table = codeTable(order);
      const lengths = new Uint8Array(literalCount + distanceCount);
      for (let index = 0; index < lengths.length;) {
        const code = symbol(table);
        if (code < 16) {
          lengths[index++] = code;
          continue;
        }
        if (code === 16 && index === 0) refuse('damaged');
        const repeated = code === 16 ? lengths[index - 1] : 0;
        const count = code === 16 ? 3 + take(2) : code === 17 ? 3 + take(3) : 11 + take(7);
        if (index + count > lengths.length) refuse('damaged');
        lengths.fill(repeated, index, index + count);
        index += count;
      }
      if (lengths[256] === 0) refuse('damaged');
      literals = codeTable(lengths.subarray(0, literalCount));
      distances = codeTable(lengths.subarray(literalCount));
    }
    while (true) {
      const code = symbol(literals);
      if (code < 256) {
        if (length === output.length) room(1);
        output[length++] = code;
        continue;
      }
      if (code === 256) break;
      if (code > 285) refuse('damaged');
      const count = LENGTH_BASE[code - 257] + take(LENGTH_EXTRA[code - 257]);
      const far = symbol(distances);
      if (far > 29) refuse('damaged');
      const distance = DISTANCE_BASE[far] + take(DISTANCE_EXTRA[far]);
      if (distance > length) refuse('damaged');
      room(count);
      for (let copied = 0; copied < count; copied++, length++) output[length] = output[length - distance];
    }
  }
  return { bytes: output.subarray(0, length), end: at - (held >> 3) };
}

const CP437 =
  'ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐' +
  '└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u00a0';

const viewOf = (bytes) => new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

const lossy = (bytes) => new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes);

function zipName(bytes) {
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return Array.from(bytes, (byte) => (byte < 128 ? String.fromCharCode(byte) : CP437[byte - 128])).join('');
  }
}

function insidePath(name) {
  const parts = [];
  for (const part of name.split('/')) {
    if (part === '..') parts.pop();
    else if (part !== '' && part !== '.') parts.push(part);
  }
  return parts.join('/');
}

function zipExtra(extra, wanted) {
  const view = viewOf(extra);
  for (let at = 0; at + 4 <= extra.length;) {
    const size = view.getUint16(at + 2, true);
    if (at + 4 + size > extra.length) return null;
    if (view.getUint16(at, true) === wanted) return extra.subarray(at + 4, at + 4 + size);
    at += 4 + size;
  }
  return null;
}

function wide(view, at) {
  const value = view.getBigUint64(at, true);
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) refuse('zip-directory-damaged');
  return Number(value);
}

function withoutStrayBytes(bytes) {
  const view = viewOf(bytes);
  const { length } = bytes;
  const ends = [];
  const endsAt = (at) => view.getUint32(at, true) === 0x06054b50;
  for (let at = length - 22; at >= Math.max(0, length - 65557 - MAX_STRAY); at--) {
    if (!endsAt(at)) continue;
    const past = at + 22 + view.getUint16(at + 20, true);
    if (past === length) return { bytes, end: at };
    if (past < length && length - past <= MAX_STRAY) ends.push({ bytes: bytes.subarray(0, past), end: at });
  }
  if (ends.length !== 1) refuse('zip-unreadable');
  for (let at = ends[0].bytes.length - 3; at <= length - 4; at++) if (endsAt(at)) refuse('zip-unreadable');
  return ends[0];
}

function zipDirectory(bytes, end, most, excess) {
  const view = viewOf(bytes);
  let count = view.getUint16(end + 10, true);
  let size = view.getUint32(end + 12, true);
  let start = view.getUint32(end + 16, true);
  if (count === 0xffff || size === 0xffffffff || start === 0xffffffff) {
    const locator = end - 20;
    if (locator < 56 || view.getUint32(locator, true) !== 0x07064b50) refuse('zip64-unsupported');
    const record = locator - 56;
    if (view.getUint32(record, true) !== 0x06064b50) refuse('zip64-unsupported');
    count = wide(view, record + 32);
    size = wide(view, record + 40);
    start = wide(view, record + 48);
    end = record;
  }
  if (count > most) refuse(excess);
  if (start + size > end || (count === 0 && end > 0)) refuse('zip-directory-damaged');
  return { at: end - size, end, shift: end - size - start };
}

function dosTime(date, time) {
  if (date === 0) return null;
  const modified = new Date(
    Date.UTC(1980 + (date >> 9), ((date >> 5) & 15) - 1, date & 31, time >> 11, (time >> 5) & 63, (time & 31) * 2),
  );
  return modified.toISOString().slice(0, -1);
}

function readZip(file, most = MAX_ENTRIES, excess = 'archive-too-many-entries') {
  const { bytes, end: record } = withoutStrayBytes(file);
  const view = viewOf(bytes);
  const { at: start, end, shift } = zipDirectory(bytes, record, most, excess);
  const entries = new Map();
  let count = 0;
  for (let at = start; at < end;) {
    if (at + 46 > end || view.getUint32(at, true) !== 0x02014b50) refuse('zip-directory-damaged');
    if (++count > most) refuse(excess);
    const nameLength = view.getUint16(at + 28, true);
    const extraLength = view.getUint16(at + 30, true);
    if (nameLength > MAX_PATH) refuse('archive-path-too-long');
    const next = at + 46 + nameLength + extraLength + view.getUint16(at + 32, true);
    if (next > end) refuse('zip-directory-damaged');
    const rawName = bytes.subarray(at + 46, at + 46 + nameLength);
    const extra = bytes.subarray(at + 46 + nameLength, at + 46 + nameLength + extraLength);
    let packed = view.getUint32(at + 20, true);
    let size = view.getUint32(at + 24, true);
    let offset = view.getUint32(at + 42, true);
    if (packed === 0xffffffff || size === 0xffffffff || offset === 0xffffffff) {
      const large = zipExtra(extra, 1);
      if (!large) refuse('zip64-damaged');
      const fields = viewOf(large);
      let field = 0;
      const value = (old) => {
        if (old !== 0xffffffff) return old;
        if (field + 8 > large.length) refuse('zip64-damaged');
        field += 8;
        return wide(fields, field - 8);
      };
      size = value(size);
      packed = value(packed);
      offset = value(offset);
    }
    const unicode = zipExtra(extra, 0x7075);
    const name = unicode && unicode.length > 5 && unicode[0] === 1 &&
      viewOf(unicode).getUint32(1, true) === crc32(rawName) ? lossy(unicode.subarray(5)) : zipName(rawName);
    if (name.length > MAX_PATH) refuse('archive-path-too-long');
    const path = insidePath(name);
    const directory = name.endsWith('/');
    const flags = view.getUint16(at + 8, true);
    const time = view.getUint16(at + 12, true);
    const record = {
      offset: offset + shift,
      packed,
      size,
      flags,
      time,
      method: view.getUint16(at + 10, true),
      crc: view.getUint32(at + 16, true),
      sealed: zipExtra(extra, 0x9901),
    };
    if (path !== '') {
      entries.delete(path);
      entries.set(path, {
        path,
        size: directory ? 0 : size,
        directory,
        modified: dosTime(view.getUint16(at + 14, true), time),
        locked: (flags & 1) !== 0,
        read: (password, limit = MAX_ENTRY_BYTES, grown = expandedLimit(bytes.length, limit)) =>
          readZipEntry(bytes, record, password, limit, grown),
      });
    }
    at = next;
  }
  return [...entries.values()];
}

function readZipEntry(bytes, entry, password, limit, grown) {
  const view = viewOf(bytes);
  if (entry.size > limit) refuse('archive-entry-too-large');
  if (entry.offset + 30 > bytes.length || view.getUint32(entry.offset, true) !== 0x04034b50)
    refuse('archive-entry-damaged');
  const start = entry.offset + 30 + view.getUint16(entry.offset + 26, true) + view.getUint16(entry.offset + 28, true);
  if (start + entry.packed > bytes.length) refuse('archive-entry-damaged');
  let content = bytes.subarray(start, start + entry.packed);
  let { method } = entry;
  let checked = true;
  const locked = (entry.flags & 1) !== 0;
  if (locked) {
    if (typeof password !== 'string') refuse('password-required');
    ({ content, method, checked } = unlockEntry(content, entry, password));
  }
  try {
    let unpacked = content;
    if (method === 8) unpacked = inflate(content, 0, Math.min(grown, entry.size)).bytes;
    else if (method !== 0) refuse('archive-entry-compression');
    if (unpacked.length !== entry.size || (checked && crc32(unpacked) !== entry.crc)) refuse('archive-entry-damaged');
    return unpacked;
  } catch (cause) {
    const longer = cause.code === 'archive-expanded-too-large' && entry.size < grown;
    if (cause.code === 'damaged' || cause.code === 'archive-entry-damaged' || (locked && longer))
      refuse(locked && checked ? 'password-incorrect' : 'archive-entry-damaged');
    throw cause;
  }
}

function zipCipher(password) {
  let first = 0x12345678;
  let second = 0x23456789;
  let third = 0x34567890;
  const step = (crc, byte) => CRC_TABLE[(crc ^ byte) & 255] ^ (crc >>> 8);
  const mix = (byte) => {
    first = step(first, byte);
    second = (Math.imul((second + (first & 255)) | 0, 134775813) + 1) | 0;
    third = step(third, second >>> 24);
  };
  for (const byte of new TextEncoder().encode(password)) mix(byte);
  return (bytes) =>
    bytes.map((byte) => {
      const key = (third | 2) & 0xffff;
      const plain = byte ^ ((Math.imul(key, key ^ 1) >>> 8) & 255);
      mix(plain);
      return plain;
    });
}

function unlockEntry(content, entry, password) {
  if (entry.method !== 99) {
    if ((entry.flags & 0x40) !== 0) refuse('encryption-unsupported');
    if (content.length < 12) refuse('archive-entry-damaged');
    const plain = zipCipher(password)(content);
    const check = (entry.flags & 8) !== 0 ? entry.time >> 8 : entry.crc >>> 24;
    if (plain[11] !== check) refuse('password-incorrect');
    return { content: plain.subarray(12), method: entry.method, checked: true };
  }
  const { sealed } = entry;
  const strength = sealed && sealed.length >= 7 ? sealed[4] : 0;
  if (strength < 1 || strength > 3) refuse('encryption-unsupported');
  const keyBytes = 8 + strength * 8;
  const saltBytes = 4 + strength * 4;
  if (content.length < saltBytes + 12) refuse('archive-entry-damaged');
  const keys = deriveKeys(new TextEncoder().encode(password), content.subarray(0, saltBytes), keyBytes * 2 + 2);
  if (keys[keyBytes * 2] !== content[saltBytes] || keys[keyBytes * 2 + 1] !== content[saltBytes + 1])
    refuse('password-incorrect');
  const body = content.subarray(saltBytes + 2, content.length - 10);
  const seal = hmac(keys.subarray(keyBytes, keyBytes * 2))(body);
  if (content.subarray(content.length - 10).some((byte, at) => byte !== seal[at])) refuse('archive-entry-damaged');
  return {
    content: aesCounter(keys.subarray(0, keyBytes), body),
    method: sealed[5] | (sealed[6] << 8),
    checked: sealed[0] === 1,
  };
}

function hashBlocks(bytes, block) {
  const tail = block / 8;
  const padded = new Uint8Array(Math.ceil((bytes.length + 1 + tail) / block) * block);
  padded.set(bytes);
  padded[bytes.length] = 0x80;
  const view = viewOf(padded);
  view.setUint32(padded.length - 8, Math.floor(bytes.length / 0x20000000));
  view.setUint32(padded.length - 4, bytes.length << 3);
  return view;
}

function wordsToBytes(words, length) {
  const digest = new DataView(new ArrayBuffer(length));
  for (let at = 0; at * 4 < length; at++) digest.setInt32(at * 4, words[at]);
  return new Uint8Array(digest.buffer);
}

const SHA1_WORDS = new Int32Array(80);

function sha1(bytes) {
  const words = SHA1_WORDS;
  const view = hashBlocks(bytes, 64);
  const state = new Int32Array([0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0]);
  for (let block = 0; block < view.byteLength; block += 64) {
    for (let at = 0; at < 80; at++) {
      if (at < 16) words[at] = view.getInt32(block + at * 4);
      else {
        const mixed = words[at - 3] ^ words[at - 8] ^ words[at - 14] ^ words[at - 16];
        words[at] = (mixed << 1) | (mixed >>> 31);
      }
    }
    let [a, b, c, d, e] = state;
    for (let at = 0; at < 80; at++) {
      const chosen =
        at < 20 ? ((b & c) | (~b & d)) + 0x5a827999
        : at < 40 ? (b ^ c ^ d) + 0x6ed9eba1
        : at < 60 ? ((b & c) | (b & d) | (c & d)) + 0x8f1bbcdc
        : (b ^ c ^ d) + 0xca62c1d6;
      const next = (((a << 5) | (a >>> 27)) + chosen + e + words[at]) | 0;
      e = d;
      d = c;
      c = (b << 30) | (b >>> 2);
      b = a;
      a = next;
    }
    state[0] += a;
    state[1] += b;
    state[2] += c;
    state[3] += d;
    state[4] += e;
  }
  return wordsToBytes(state, 20);
}

function hmac(key, hash = sha1, size = 64) {
  const block = new Uint8Array(size);
  block.set(key.length > size ? hash(key) : key);
  const inner = block.map((byte) => byte ^ 0x36);
  const outer = block.map((byte) => byte ^ 0x5c);
  return (bytes) => hash(joined(outer, hash(joined(inner, bytes))));
}

function deriveKeys(password, salt, length, rounds = 1000) {
  const sign = hmac(password);
  const derived = new Uint8Array(length);
  for (let index = 1, at = 0; at < length; index++, at += 20) {
    const seed = new Uint8Array(salt.length + 4);
    seed.set(salt);
    viewOf(seed).setUint32(salt.length, index);
    let round = sign(seed);
    const block = round.slice();
    for (let count = 1; count < rounds; count++) {
      round = sign(round);
      for (let byte = 0; byte < 20; byte++) block[byte] ^= round[byte];
    }
    derived.set(block.subarray(0, Math.min(20, length - at)), at);
  }
  return derived;
}

const double = (byte) => ((byte << 1) ^ (byte & 0x80 ? 0x11b : 0)) & 255;

const AES_BOX = (() => {
  const box = new Uint8Array(256);
  let power = 1;
  let inverse = 1;
  do {
    power ^= double(power);
    inverse ^= inverse << 1;
    inverse ^= inverse << 2;
    inverse ^= inverse << 4;
    inverse &= 255;
    if (inverse & 0x80) inverse ^= 9;
    let mixed = inverse;
    for (let turn = 1; turn < 5; turn++) mixed ^= (inverse << turn) | (inverse >> (8 - turn));
    box[power] = (mixed ^ 0x63) & 255;
  } while (power !== 1);
  box[0] = 0x63;
  return box;
})();

const AES_ROUND = Uint32Array.from(AES_BOX, (byte) => {
  const twice = double(byte);
  return ((twice << 24) | (byte << 16) | (byte << 8) | (twice ^ byte)) >>> 0;
});

const turnRight = (word, by) => (word >>> by) | (word << (32 - by));

function aesKeyWords(key) {
  const substitute = (word) =>
    (AES_BOX[word >>> 24] << 24) | (AES_BOX[(word >>> 16) & 255] << 16) |
    (AES_BOX[(word >>> 8) & 255] << 8) | AES_BOX[word & 255];
  const keyWords = key.length / 4;
  const words = new Int32Array((keyWords + 7) * 4);
  for (let at = 0, constant = 1; at < words.length; at++) {
    if (at < keyWords) {
      words[at] = viewOf(key).getInt32(at * 4);
      continue;
    }
    let word = words[at - 1];
    if (at % keyWords === 0) {
      word = substitute(turnRight(word, 24)) ^ (constant << 24);
      constant = double(constant);
    } else if (keyWords > 6 && at % keyWords === 4) word = substitute(word);
    words[at] = words[at - keyWords] ^ word;
  }
  return words;
}

function aesCounter(key, bytes) {
  const rounds = key.length / 4 + 6;
  const words = aesKeyWords(key);
  const output = bytes.slice();
  const counter = new Uint8Array(16);
  const stream = new Uint8Array(16);
  const counts = viewOf(counter);
  const streams = viewOf(stream);
  let state = new Int32Array(4);
  let next = new Int32Array(4);
  for (let start = 0; start < bytes.length; start += 16) {
    for (let at = 0; at < 16 && ++counter[at] === 256; at++);
    for (let at = 0; at < 4; at++) state[at] = counts.getInt32(at * 4) ^ words[at];
    for (let round = 1; round < rounds; round++) {
      for (let at = 0; at < 4; at++)
        next[at] =
          AES_ROUND[state[at] >>> 24] ^
          turnRight(AES_ROUND[(state[(at + 1) & 3] >>> 16) & 255], 8) ^
          turnRight(AES_ROUND[(state[(at + 2) & 3] >>> 8) & 255], 16) ^
          turnRight(AES_ROUND[state[(at + 3) & 3] & 255], 24) ^
          words[round * 4 + at];
      [state, next] = [next, state];
    }
    for (let at = 0; at < 4; at++)
      streams.setInt32(
        at * 4,
        ((AES_BOX[state[at] >>> 24] << 24) | (AES_BOX[(state[(at + 1) & 3] >>> 16) & 255] << 16) |
          (AES_BOX[(state[(at + 2) & 3] >>> 8) & 255] << 8) | AES_BOX[state[(at + 3) & 3] & 255]) ^
          words[rounds * 4 + at],
      );
    for (let at = 0; at < 16 && start + at < output.length; at++) output[start + at] ^= stream[at];
  }
  return output;
}

function readGzip(bytes) {
  const limit = expandedLimit(bytes.length, Math.max(MAX_EXPANDED_BYTES, bytes.length));
  const members = [];
  let total = 0;
  let name = '';
  for (let at = 0; at < bytes.length;) {
    if (members.length > 0 && bytes.subarray(at).every((byte) => byte === 0)) break;
    if (members.length >= MAX_GZIP_MEMBERS) refuse('archive-too-many-entries');
    if (at + 18 > bytes.length || bytes[at] !== 0x1f || bytes[at + 1] !== 0x8b || bytes[at + 2] !== 8) refuse('damaged');
    const flags = bytes[at + 3];
    let start = at + 10;
    if (flags & 4) start += 2 + bytes[start] + bytes[start + 1] * 256;
    const text = () => {
      const from = start;
      while (start < bytes.length && bytes[start] !== 0) start++;
      return bytes.subarray(from, start++);
    };
    if (flags & 8) name = members.length === 0 ? zipName(text().slice(0, MAX_PATH)) : (text(), name);
    if (flags & 16) text();
    if (flags & 2) start += 2;
    const { bytes: member, end } = inflate(bytes, start, limit - total);
    if (end + 8 > bytes.length) refuse('damaged');
    const view = viewOf(bytes);
    if (view.getUint32(end, true) !== crc32(member) || view.getUint32(end + 4, true) !== member.length) refuse('damaged');
    members.push(member.slice());
    total += member.length;
    at = end + 8;
  }
  return { bytes: members.length === 1 ? members[0] : joined(...members), name };
}

function tarText(bytes) {
  const end = bytes.indexOf(0);
  return lossy(end < 0 ? bytes : bytes.subarray(0, end));
}

function tarNumber(bytes) {
  if (bytes[0] & 0x80) {
    let value = BigInt(bytes[0] & 0x40 ? bytes[0] - 0x100 : bytes[0] & 0x7f);
    for (const byte of bytes.subarray(1)) value = value * 256n + BigInt(byte);
    return Number(value);
  }
  const text = tarText(bytes).trim();
  if (!/^[0-7]*$/.test(text)) refuse('tar-numeric-format');
  return Number.parseInt(text || '0', 8);
}

function tarHeaderHolds(header) {
  const text = tarText(header.subarray(148, 156)).trim();
  if (!/^[0-7]+$/.test(text)) return false;
  let sum = 0;
  let signed = 0;
  for (let at = 0; at < 512; at++) {
    const byte = at >= 148 && at < 156 ? 32 : header[at];
    sum += byte;
    signed += byte < 128 ? byte : byte - 256;
  }
  const stored = Number.parseInt(text, 8);
  return stored !== 0 && (stored === sum || stored === signed);
}

function paxRecords(content) {
  const records = {};
  for (let at = 0; at < content.length;) {
    const space = content.indexOf(32, at);
    if (space < at || space - at > 10) refuse('tar-metadata-damaged');
    const digits = lossy(content.subarray(at, space));
    const end = at + Number(digits);
    if (!/^[1-9]\d*$/.test(digits) || end > content.length || end <= space + 1 || content[end - 1] !== 10)
      refuse('tar-metadata-damaged');
    const record = lossy(content.subarray(space + 1, end - 1));
    const equals = record.indexOf('=');
    if (equals < 1) refuse('tar-metadata-damaged');
    const key = record.slice(0, equals);
    if (['path', 'linkpath', 'size', 'mtime'].includes(key)) records[key] = record.slice(equals + 1);
    at = end;
  }
  return records;
}

function readTar(bytes) {
  const entries = new Map();
  let shared = {};
  let own = {};
  let count = 0;
  for (let at = 0; at + 512 <= bytes.length;) {
    const header = bytes.subarray(at, at + 512);
    if (header.every((byte) => byte === 0)) break;
    if (++count > MAX_ENTRIES * 3) refuse('archive-too-many-entries');
    if (!tarHeaderHolds(header)) refuse('tar-header-damaged');
    const type = String.fromCharCode(header[156] || 48);
    const describes = 'LKxg'.includes(type);
    const records = describes ? {} : { ...shared, ...own };
    if (records.size !== undefined && !/^\d+$/.test(records.size)) refuse('archive-entry-damaged');
    const size = records.size !== undefined ? Number(records.size) : tarNumber(header.subarray(124, 136));
    if (!Number.isSafeInteger(size) || size < 0 || at + 512 + size > bytes.length) refuse('archive-entry-damaged');
    const content = bytes.subarray(at + 512, at + 512 + size);
    at += 512 + Math.ceil(size / 512) * 512;
    if (describes) {
      if (size > MAX_TAR_METADATA) refuse('archive-metadata-too-large');
      if (type === 'L') own.path = tarText(content);
      else if (type === 'K') own.linkpath = tarText(content);
      else if (type === 'x') own = { ...own, ...paxRecords(content) };
      else shared = { ...shared, ...paxRecords(content) };
      continue;
    }
    own = {};
    const prefix = tarText(header.subarray(257, 263)) === 'ustar' && header[263] === 48 ? tarText(header.subarray(345, 500)) : '';
    const name = records.path || [prefix, tarText(header.subarray(0, 100))].filter(Boolean).join('/');
    if (name.length > MAX_PATH) refuse('archive-path-too-long');
    const path = insidePath(name);
    if (path === '') continue;
    const linked = type === '1' ? entries.get(insidePath(records.linkpath || tarText(header.subarray(157, 257)))) : null;
    entries.delete(path);
    const directory = type === '5' || (type !== '1' && name.endsWith('/'));
    if (!directory && !linked && !'07'.includes(type)) continue;
    const seconds = records.mtime !== undefined ? Number(records.mtime) : tarNumber(header.subarray(136, 148));
    const modified = new Date(seconds * 1000);
    if (entries.size >= MAX_ENTRIES) refuse('archive-too-many-entries');
    entries.set(path, {
      path,
      size: directory ? 0 : linked ? linked.size : size,
      directory,
      modified: Number.isNaN(modified.getTime()) ? null : modified.toISOString(),
      locked: false,
      read: linked ? linked.read : () => (size > MAX_ENTRY_BYTES ? refuse('archive-entry-too-large') : content),
    });
  }
  if (entries.size === 0) refuse('archive-empty');
  return [...entries.values()];
}

function toBase64(bytes) {
  let text = '';
  for (let at = 0; at < bytes.length; at += 32766) text += btoa(String.fromCharCode(...bytes.subarray(at, at + 32766)));
  return text;
}

const fromBase64 = (text) => {
  const letters = atob(text);
  const bytes = new Uint8Array(letters.length);
  for (let at = 0; at < letters.length; at++) bytes[at] = letters.charCodeAt(at);
  return bytes;
};

function readArchive(name, bytes) {
  const base = name.slice(name.lastIndexOf('/') + 1);
  const view = viewOf(bytes);
  const start = bytes.length >= 4 ? view.getUint32(0, true) : 0;
  if (/\.(zip|jar)$/i.test(base) || start === 0x04034b50 || start === 0x06054b50) return readZip(bytes);
  if (/\.(gz|tgz)$/i.test(base) || (start & 0xffff) === 0x8b1f) {
    const { bytes: content } = readGzip(bytes);
    const inner = base.replace(/\.gz$/i, '') || 'contents';
    if (/\.(tar|tgz)$/i.test(inner) || (content.length >= 512 && tarHeaderHolds(content.subarray(0, 512))))
      return readTar(content);
    return [{
      path: inner,
      size: content.length,
      directory: false,
      modified: null,
      locked: false,
      read: () => (content.length > MAX_ENTRY_BYTES ? refuse('archive-entry-too-large') : content),
    }];
  }
  return readTar(bytes);
}
