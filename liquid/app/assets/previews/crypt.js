'use strict';
const HASH_PRIMES = [2];
for (let number = 3; HASH_PRIMES.length < 80; number += 2)
  if (HASH_PRIMES.every((prime) => number % prime !== 0)) HASH_PRIMES.push(number);

function rootBits(prime, root) {
  const target = BigInt(prime) << BigInt(64 * root);
  let low = 0n;
  let high = 1n << 72n;
  while (high - low > 1n) {
    const middle = (low + high) >> 1n;
    if (middle ** BigInt(root) <= target) low = middle;
    else high = middle;
  }
  return low & 0xffffffffffffffffn;
}

const halves = (values) =>
  Int32Array.from(values.flatMap((value) => [Number(value >> 32n), Number(value & 0xffffffffn)]));
const HASH_ROUNDS = halves(HASH_PRIMES.map((prime) => rootBits(prime, 3)));
const HASH_START = halves(HASH_PRIMES.slice(0, 8).map((prime) => rootBits(prime, 2)));
const HASH_START_384 = halves(HASH_PRIMES.slice(8, 16).map((prime) => rootBits(prime, 2)));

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
  const digest = new Uint8Array(length);
  for (let at = 0; at * 4 < length; at++) viewOf(digest).setInt32(at * 4, words[at]);
  return digest;
}

function sha256(bytes) {
  const view = hashBlocks(bytes, 64);
  const state = Int32Array.from({ length: 8 }, (_, at) => HASH_START[at * 2]);
  const words = new Int32Array(64);
  for (let block = 0; block < view.byteLength; block += 64) {
    for (let at = 0; at < 64; at++) {
      if (at < 16) {
        words[at] = view.getInt32(block + at * 4);
        continue;
      }
      const early = words[at - 15];
      const late = words[at - 2];
      words[at] = words[at - 16] + (turnRight(early, 7) ^ turnRight(early, 18) ^ (early >>> 3)) +
        words[at - 7] + (turnRight(late, 17) ^ turnRight(late, 19) ^ (late >>> 10));
    }
    let [a, b, c, d, e, f, g, h] = state;
    for (let at = 0; at < 64; at++) {
      const first = (h + (turnRight(e, 6) ^ turnRight(e, 11) ^ turnRight(e, 25)) + ((e & f) ^ (~e & g)) + HASH_ROUNDS[at * 2] + words[at]) | 0;
      const second = ((turnRight(a, 2) ^ turnRight(a, 13) ^ turnRight(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
      h = g;
      g = f;
      f = e;
      e = (d + first) | 0;
      d = c;
      c = b;
      b = a;
      a = (first + second) | 0;
    }
    [a, b, c, d, e, f, g, h].forEach((value, at) => (state[at] += value));
  }
  return wordsToBytes(state, 32);
}

const WIDE = 0x100000000;

function wideHash(bytes, start, length) {
  const view = hashBlocks(bytes, 128);
  const state = start.slice();
  const words = new Int32Array(160);
  const now = new Int32Array(16);
  for (let block = 0; block < view.byteLength; block += 128) {
    for (let at = 0; at < 32; at++) words[at] = view.getInt32(block + at * 4);
    for (let at = 32; at < 160; at += 2) {
      const eh = words[at - 30];
      const el = words[at - 29];
      const lh = words[at - 4];
      const ll = words[at - 3];
      const earlyHigh = ((eh >>> 1) | (el << 31)) ^ ((eh >>> 8) | (el << 24)) ^ (eh >>> 7);
      const earlyLow = ((el >>> 1) | (eh << 31)) ^ ((el >>> 8) | (eh << 24)) ^ ((el >>> 7) | (eh << 25));
      const lateHigh = ((lh >>> 19) | (ll << 13)) ^ ((ll >>> 29) | (lh << 3)) ^ (lh >>> 6);
      const lateLow = ((ll >>> 19) | (lh << 13)) ^ ((lh >>> 29) | (ll << 3)) ^ ((ll >>> 6) | (lh << 26));
      const low = (words[at - 31] >>> 0) + (earlyLow >>> 0) + (words[at - 13] >>> 0) + (lateLow >>> 0);
      words[at + 1] = low;
      words[at] = words[at - 32] + earlyHigh + words[at - 14] + lateHigh + Math.floor(low / WIDE);
    }
    now.set(state);
    for (let at = 0; at < 160; at += 2) {
      const ah = now[0];
      const al = now[1];
      const bh = now[2];
      const bl = now[3];
      const ch = now[4];
      const cl = now[5];
      const eh = now[8];
      const el = now[9];
      const fh = now[10];
      const fl = now[11];
      const gh = now[12];
      const gl = now[13];
      const mixHigh = ((eh >>> 14) | (el << 18)) ^ ((eh >>> 18) | (el << 14)) ^ ((el >>> 9) | (eh << 23));
      const mixLow = ((el >>> 14) | (eh << 18)) ^ ((el >>> 18) | (eh << 14)) ^ ((eh >>> 9) | (el << 23));
      const low = (now[15] >>> 0) + (mixLow >>> 0) + (((el & fl) ^ (~el & gl)) >>> 0) +
        (HASH_ROUNDS[at + 1] >>> 0) + (words[at + 1] >>> 0);
      const high = (now[14] + mixHigh + ((eh & fh) ^ (~eh & gh)) + HASH_ROUNDS[at] + words[at] + Math.floor(low / WIDE)) | 0;
      const sumHigh = ((ah >>> 28) | (al << 4)) ^ ((al >>> 2) | (ah << 30)) ^ ((al >>> 7) | (ah << 25));
      const sumLow = ((al >>> 28) | (ah << 4)) ^ ((ah >>> 2) | (al << 30)) ^ ((ah >>> 7) | (al << 25));
      const other = (sumLow >>> 0) + (((al & bl) ^ (al & cl) ^ (bl & cl)) >>> 0);
      const otherHigh = (sumHigh + ((ah & bh) ^ (ah & ch) ^ (bh & ch)) + Math.floor(other / WIDE)) | 0;
      const nextE = (now[7] >>> 0) + (low % WIDE);
      const upperE = now[6] + high + Math.floor(nextE / WIDE);
      const nextA = (low % WIDE) + (other % WIDE);
      for (let part = 15; part > 1; part--) now[part] = now[part - 2];
      now[9] = nextE;
      now[8] = upperE;
      now[1] = nextA;
      now[0] = high + otherHigh + Math.floor(nextA / WIDE);
    }
    for (let at = 0; at < 16; at += 2) {
      const low = (state[at + 1] >>> 0) + (now[at + 1] >>> 0);
      state[at + 1] = low;
      state[at] += now[at] + Math.floor(low / WIDE);
    }
  }
  return wordsToBytes(state, length);
}

const sha384 = (bytes) => wideHash(bytes, HASH_START_384, 48);
const sha512 = (bytes) => wideHash(bytes, HASH_START, 64);

const joined = (...parts) => {
  const bytes = new Uint8Array(parts.reduce((length, part) => length + part.length, 0));
  let at = 0;
  for (const part of parts) {
    bytes.set(part, at);
    at += part.length;
  }
  return bytes;
};

const sameBytes = (left, right) => left.length === right.length && left.every((byte, at) => byte === right[at]);

const harmedLock = () => refuse('office-invalid');

function base64Field(value) {
  try {
    return value ? fromBase64(value) : harmedLock();
  } catch {
    return harmedLock();
  }
}

const AES_UNBOX = new Uint8Array(256);
AES_BOX.forEach((byte, at) => (AES_UNBOX[byte] = at));

const AES_UNMIX = Uint32Array.from({ length: 256 }, (_, byte) => {
  const two = double(byte);
  const four = double(two);
  const eight = double(four);
  return (((eight ^ four ^ two) << 24) | ((eight ^ byte) << 16) | ((eight ^ four ^ byte) << 8) | (eight ^ two ^ byte)) >>> 0;
});

const AES_UNROUND = AES_UNMIX.map((_, byte) => AES_UNMIX[AES_UNBOX[byte]]);

function aesDecrypt(key, bytes, start) {
  if (bytes.length % 16 !== 0) harmedLock();
  const words = aesKeyWords(key);
  const rounds = key.length / 4 + 6;
  const unmix = (word) =>
    AES_UNMIX[word >>> 24] ^ turnRight(AES_UNMIX[(word >>> 16) & 255], 8) ^
    turnRight(AES_UNMIX[(word >>> 8) & 255], 16) ^ turnRight(AES_UNMIX[word & 255], 24);
  for (let at = 4; at < rounds * 4; at++) words[at] = unmix(words[at]);
  const input = viewOf(bytes);
  const output = new Uint8Array(bytes.length);
  const result = viewOf(output);
  const before = new Int32Array(4);
  if (start) for (let at = 0; at < 4; at++) before[at] = viewOf(start).getInt32(at * 4);
  let state = new Int32Array(4);
  let next = new Int32Array(4);
  const last = (at) =>
    (AES_UNBOX[state[at] >>> 24] << 24) | (AES_UNBOX[(state[(at + 3) & 3] >>> 16) & 255] << 16) |
    (AES_UNBOX[(state[(at + 2) & 3] >>> 8) & 255] << 8) | AES_UNBOX[state[(at + 1) & 3] & 255];
  for (let block = 0; block < bytes.length; block += 16) {
    for (let at = 0; at < 4; at++) state[at] = input.getInt32(block + at * 4) ^ words[rounds * 4 + at];
    for (let round = rounds - 1; round > 0; round--) {
      for (let at = 0; at < 4; at++)
        next[at] =
          AES_UNROUND[state[at] >>> 24] ^
          turnRight(AES_UNROUND[(state[(at + 3) & 3] >>> 16) & 255], 8) ^
          turnRight(AES_UNROUND[(state[(at + 2) & 3] >>> 8) & 255], 16) ^
          turnRight(AES_UNROUND[state[(at + 1) & 3] & 255], 24) ^
          words[round * 4 + at];
      [state, next] = [next, state];
    }
    for (let at = 0; at < 4; at++) {
      result.setInt32(block + at * 4, last(at) ^ words[at] ^ before[at]);
      if (start) before[at] = input.getInt32(block + at * 4);
    }
  }
  return output;
}
