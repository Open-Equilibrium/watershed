'use strict';
const END_OF_CHAIN = 0xfffffffe;
const MAX_DIRECTORY_BYTES = 1024 * 1024;
const isCompoundFile = (bytes) =>
  bytes.length >= 8 && viewOf(bytes).getUint32(0) === 0xd0cf11e0 && viewOf(bytes).getUint32(4) === 0xa1b11ae1;
function lockedStreams(bytes) {
  const view = viewOf(bytes);
  if (bytes.length < 512) harmedLock();
  const version = view.getUint16(26, true);
  const shift = view.getUint16(30, true);
  if (
    view.getUint16(28, true) !== 0xfffe ||
    view.getUint16(32, true) !== 6 ||
    view.getUint32(56, true) !== 4096 ||
    !((version === 3 && shift === 9) || (version === 4 && shift === 12))
  )
    harmedLock();
  const sectorSize = 2 ** shift;
  const sectorCount = bytes.length / sectorSize - 1;
  if (!Number.isInteger(sectorCount) || sectorCount < 1) harmedLock();
  function sector(id) {
    if (id >= sectorCount) harmedLock();
    return bytes.subarray((id + 1) * sectorSize, (id + 2) * sectorSize);
  }
  const fatCount = view.getUint32(44, true);
  const difatCount = view.getUint32(72, true);
  if (fatCount > sectorCount || difatCount > sectorCount) harmedLock();
  const fat = [];
  const used = new Set();
  function reserve(id) {
    if (used.has(id)) harmedLock();
    used.add(id);
    return sector(id);
  }
  function addFat(id) {
    const data = reserve(id);
    fat.push(viewOf(data));
  }
  for (let i = 0; i < Math.min(109, fatCount); i++) addFat(view.getUint32(76 + i * 4, true));
  let difat = view.getUint32(68, true);
  for (let i = 0; i < difatCount; i++) {
    const data = reserve(difat);
    const table = viewOf(data);
    for (let offset = 0; offset < sectorSize - 4 && fat.length < fatCount; offset += 4)
      addFat(table.getUint32(offset, true));
    difat = table.getUint32(sectorSize - 4, true);
  }
  if (fat.length !== fatCount) harmedLock();
  function readChain(start, maxBytes, size) {
    const chunks = [];
    for (let id = start; id !== END_OF_CHAIN; ) {
      if (chunks.length >= Math.ceil(maxBytes / sectorSize)) harmedLock();
      chunks.push(reserve(id));
      const fatOffset = id * 4;
      const table = fat[Math.floor(fatOffset / sectorSize)];
      if (!table) harmedLock();
      id = table.getUint32(fatOffset % sectorSize, true);
    }
    const capacity = chunks.length * sectorSize;
    if (size !== undefined && chunks.length !== Math.ceil(size / sectorSize)) harmedLock();
    const data = new Uint8Array(capacity);
    chunks.forEach((chunk, index) => data.set(chunk, index * sectorSize));
    return data.subarray(0, size ?? capacity);
  }
  const directory = readChain(view.getUint32(48, true), MAX_DIRECTORY_BYTES);
  const entries = viewOf(directory);
  const decoder = new TextDecoder('utf-16le');
  function entryAt(index) {
    const offset = index * 128;
    if (offset + 128 > directory.length) harmedLock();
    return {
      offset,
      type: entries.getUint8(offset + 66),
      start: entries.getUint32(offset + 116, true),
      size:
        version === 3
          ? entries.getUint32(offset + 120, true)
          : Number(entries.getBigUint64(offset + 120, true)),
    };
  }
  const root = entryAt(0);
  if (root.type !== 5) harmedLock();
  const pending = [entries.getUint32(76, true)];
  const seen = new Set();
  const streams = new Map();
  while (pending.length > 0) {
    const index = pending.pop();
    if (index === 0xffffffff) continue;
    if (seen.has(index)) harmedLock();
    seen.add(index);
    const entry = entryAt(index);
    const length = entries.getUint16(entry.offset + 64, true);
    if (length < 2 || length > 64 || length % 2 !== 0) harmedLock();
    const name = decoder.decode(directory.subarray(entry.offset, entry.offset + length - 2));
    if (entry.type === 2 && (name === 'EncryptionInfo' || name === 'EncryptedPackage')) {
      if (streams.has(name)) harmedLock();
      streams.set(name, entry);
    }
    pending.push(entries.getUint32(entry.offset + 68, true), entries.getUint32(entry.offset + 72, true));
  }
  const info = streams.get('EncryptionInfo');
  const pkg = streams.get('EncryptedPackage');
  if (!info || !pkg) refuse('office-not-open-xml');
  if (info.size < 8 || info.size > 64 * 1024 || pkg.size < 24 || pkg.size > bytes.length) harmedLock();
  const miniUsed = new Set();
  let miniStream;
  let miniFat;
  function readStream(entry) {
    if (entry.size >= 4096) return readChain(entry.start, entry.size, entry.size);
    miniStream ??= readChain(root.start, Math.min(root.size, bytes.length), root.size);
    miniFat ??= viewOf(
      readChain(view.getUint32(60, true), bytes.length, view.getUint32(64, true) * sectorSize),
    );
    const result = new Uint8Array(entry.size);
    let id = entry.start;
    for (let offset = 0; offset < entry.size; offset += 64) {
      if (miniUsed.has(id) || id * 64 + 64 > miniStream.length || id * 4 + 4 > miniFat.byteLength) harmedLock();
      miniUsed.add(id);
      result.set(miniStream.subarray(id * 64, id * 64 + Math.min(64, entry.size - offset)), offset);
      id = miniFat.getUint32(id * 4, true);
    }
    if (id !== END_OF_CHAIN) harmedLock();
    return result;
  }
  return { info: readStream(info), package: readStream(pkg) };
}
const ENCRYPTION_NS = 'http://schemas.microsoft.com/office/2006/encryption';
const PASSWORD_NS = 'http://schemas.microsoft.com/office/2006/keyEncryptor/password';
const AGILE_HASHES = {
  SHA1: { digest: sha1, length: 20, block: 64 },
  SHA256: { digest: sha256, length: 32, block: 64 },
  SHA384: { digest: sha384, length: 48, block: 128 },
  SHA512: { digest: sha512, length: 64, block: 128 },
};
function uint32(number) {
  const bytes = new Uint8Array(4);
  new DataView(bytes.buffer).setUint32(0, number, true);
  return bytes;
}
function pad(bytes, length) {
  const output = new Uint8Array(length).fill(0x36);
  output.set(bytes.subarray(0, length));
  return output;
}
function passwordHash(digest, salt, password, spins) {
  const utf16 = new Uint8Array(password.length * 2);
  const view = new DataView(utf16.buffer);
  for (let i = 0; i < password.length; i++) view.setUint16(i * 2, password.charCodeAt(i), true);
  const block = new Uint8Array(4 + digest(salt).length);
  const counter = new DataView(block.buffer);
  block.set(digest(joined(salt, utf16)), 4);
  for (let i = 0; i < spins; i++) {
    counter.setUint32(0, i, true);
    block.set(digest(block), 4);
  }
  return block.subarray(4);
}
function agileParameters(attrs) {
  const algorithm = attrs.hashAlgorithm;
  if (!Object.hasOwn(AGILE_HASHES, algorithm)) refuse('encryption-unsupported');
  const hash = AGILE_HASHES[algorithm];
  const keyBytes = Number(attrs.keyBits) / 8;
  if (
    attrs.cipherAlgorithm !== 'AES' ||
    attrs.cipherChaining !== 'ChainingModeCBC' ||
    Number(attrs.blockSize) !== 16 ||
    ![16, 24, 32].includes(keyBytes)
  )
    refuse('encryption-unsupported');
  const salt = base64Field(attrs.saltValue);
  if (salt.length !== Number(attrs.saltSize) || salt.length > 64 || salt.length === 0) harmedLock();
  return { hash, keyBytes, salt };
}
function agileDecrypt(info, pkg, size, password) {
  let data;
  let key;
  let integrity;
  const parser = xmlParser('office-invalid');
  parser.on('opentag', (tag) => {
    if (tag.uri === ENCRYPTION_NS && tag.local === 'keyData')
      data = Object.fromEntries(Object.values(tag.attributes).map((attr) => [attr.local, attr.value]));
    if (tag.uri === PASSWORD_NS && tag.local === 'encryptedKey')
      key = Object.fromEntries(Object.values(tag.attributes).map((attr) => [attr.local, attr.value]));
    if (tag.uri === ENCRYPTION_NS && tag.local === 'dataIntegrity')
      integrity = Object.fromEntries(Object.values(tag.attributes).map((attr) => [attr.local, attr.value]));
  });
  parser.write(new TextDecoder().decode(info.subarray(8))).close();
  if (!data) harmedLock();
  if (!key) refuse('encryption-unsupported');
  const dataParams = agileParameters(data);
  const keyParams = agileParameters(key);
  const spins = Number(key.spinCount);
  if (!Number.isSafeInteger(spins) || spins < 0 || spins > 1_000_000) refuse('encryption-unsupported');
  if (password == null) refuse('password-required');
  const secret = passwordHash(keyParams.hash.digest, keyParams.salt, password, spins);
  const decryptKeyValue = (value, block) => {
    const aesKey = pad(keyParams.hash.digest(joined(secret, new Uint8Array(block))), keyParams.keyBytes);
    return aesDecrypt(aesKey, base64Field(value), pad(keyParams.salt, 16));
  };
  const verifier = decryptKeyValue(
    key.encryptedVerifierHashInput,
    [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79],
  );
  const expected = decryptKeyValue(
    key.encryptedVerifierHashValue,
    [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e],
  );
  const actual = keyParams.hash.digest(verifier.subarray(0, keyParams.salt.length));
  if (!sameBytes(actual, expected.subarray(0, actual.length))) refuse('password-incorrect');
  const dataKey = decryptKeyValue(
    key.encryptedKeyValue,
    [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6],
  ).subarray(0, dataParams.keyBytes);
  const decrypt = (block, value) =>
    aesDecrypt(dataKey, value, pad(dataParams.hash.digest(joined(dataParams.salt, block)), 16));
  if (integrity) {
    const digestSize = dataParams.hash.length;
    const hmacKey = decrypt(
      new Uint8Array([0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6]),
      base64Field(integrity.encryptedHmacKey),
    );
    const digest = decrypt(
      new Uint8Array([0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33]),
      base64Field(integrity.encryptedHmacValue),
    );
    if (!sameBytes(hmac(hmacKey.subarray(0, digestSize), dataParams.hash.digest, dataParams.hash.block)(pkg), digest.subarray(0, digestSize)))
      harmedLock();
  }
  const output = new Uint8Array(size);
  for (let offset = 0; offset < size; offset += 4096) {
    const length = Math.min(size - offset, 4096);
    const chunk = decrypt(
      uint32(offset / 4096),
      pkg.subarray(8 + offset, 8 + offset + Math.ceil(length / 16) * 16),
    );
    output.set(chunk.subarray(0, length), offset);
  }
  return output;
}
function standardDecrypt(info, pkg, size, password) {
  if (info.length < 44) harmedLock();
  const view = viewOf(info);
  const verifierOffset = 12 + view.getUint32(8, true);
  const keyBits = view.getUint32(28, true);
  const algorithm = view.getUint32(20, true);
  if (
    ![128, 192, 256].includes(keyBits) ||
    algorithm !== 0x660e + (keyBits - 128) / 64 ||
    view.getUint32(24, true) !== 0x8004
  )
    refuse('encryption-unsupported');
  if (
    verifierOffset < 44 ||
    verifierOffset + 72 > info.length ||
    view.getUint32(verifierOffset, true) !== 16 ||
    view.getUint32(verifierOffset + 36, true) !== 20
  )
    harmedLock();
  if (password == null) refuse('password-required');
  const salt = info.subarray(verifierOffset + 4, verifierOffset + 20);
  const secret = passwordHash(sha1, salt, password, 50_000);
  const hash = sha1(joined(secret, uint32(0)));
  const key = joined(
    ...[0x36, 0x5c].map((byte) => {
      const block = new Uint8Array(64).fill(byte);
      hash.forEach((value, i) => {
        block[i] = value ^ byte;
      });
      return sha1(block);
    }),
  ).subarray(0, keyBits / 8);
  const verifier = aesDecrypt(key, info.subarray(verifierOffset + 20, verifierOffset + 36));
  const digest = aesDecrypt(key, info.subarray(verifierOffset + 40, verifierOffset + 72));
  if (!sameBytes(sha1(verifier), digest.subarray(0, 20))) refuse('password-incorrect');
  return aesDecrypt(key, pkg.subarray(8)).slice(0, size);
}
function decryptOffice(bytes, password) {
  const { info, package: pkg } = lockedStreams(bytes);
  const size = Number(viewOf(pkg).getBigUint64(0, true));
  if (size < 22 || Math.ceil(size / 16) * 16 !== pkg.length - 8) harmedLock();
  const header = viewOf(info);
  const major = header.getUint16(0, true);
  const minor = header.getUint16(2, true);
  if (major === 4 && minor === 4) return agileDecrypt(info, pkg, size, password);
  if ((major === 2 || major === 3 || major === 4) && minor === 2)
    return standardDecrypt(info, pkg, size, password);
  refuse('encryption-unsupported');
}
