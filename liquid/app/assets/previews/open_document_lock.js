'use strict';
const manifest = 'manifest:';
const manifestAlgorithm = 'urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#';
function plainPart(compressed, size) {
  try {
    return inflate(compressed, 0, size).bytes;
  } catch {
    return harmedLock();
  }
}

function unlockOpenDocument(parts, password) {
  const source = parts.get('META-INF/manifest.xml');
  if (!source?.length) return;
  const locked = find(documentXml(source), manifest + 'file-entry').flatMap((entry) => {
    const encryption = find(entry, manifest + 'encryption-data')[0];
    if (!encryption) return [];
    const path = entry.attrs[manifest + 'full-path'];
    const size = Number(entry.attrs[manifest + 'size']);
    const key = find(encryption, manifest + 'key-derivation')[0]?.attrs;
    const algorithm = find(encryption, manifest + 'algorithm')[0]?.attrs;
    const start = find(encryption, manifest + 'start-key-generation')[0]?.attrs;
    const cipher = algorithm?.[manifest + 'algorithm-name'];
    const keyBytes =
      Number(/^http:\/\/www\.w3\.org\/2001\/04\/xmlenc#aes(128|192|256)-cbc$/.exec(cipher ?? '')?.[1]) / 8;
    const derivation = key?.[manifest + 'key-derivation-name'];
    const startName = start?.[manifest + 'start-key-generation-name'];
    const check = encryption.attrs[manifest + 'checksum-type'];
    if (
      !key ||
      !algorithm ||
      !Number.isFinite(keyBytes) ||
      (derivation !== 'PBKDF2' && derivation !== manifestAlgorithm + 'pbkdf2') ||
      (startName &&
        startName !== 'SHA1' &&
        startName !== 'http://www.w3.org/2000/09/xmldsig#sha1' &&
        startName !== 'http://www.w3.org/2000/09/xmldsig#sha256' &&
        startName !== 'http://www.w3.org/2001/04/xmlenc#sha256') ||
      (check !== 'SHA1/1K' &&
        check !== manifestAlgorithm + 'sha1-1k' &&
        check !== manifestAlgorithm + 'sha256-1k')
    )
      refuse('encryption-unsupported');
    const iterations = Number(key[manifest + 'iteration-count']);
    if (!Number.isSafeInteger(iterations) || iterations < 1) harmedLock();
    if (!path || !Number.isSafeInteger(size) || size < 0) harmedLock();
    return [
      {
        path,
        size,
        iterations,
        keyBytes,
        iv: base64Field(algorithm[manifest + 'initialisation-vector']),
        salt: base64Field(key[manifest + 'salt']),
        expected: base64Field(encryption.attrs[manifest + 'checksum']),
        startHash: startName?.endsWith('sha256') ? sha256 : sha1,
        checksum: check.endsWith('sha256-1k') ? sha256 : sha1,
      },
    ];
  });
  if (locked.length === 0) return;
  if (locked.some((part) => part.path === 'encrypted-package')) refuse('encryption-unsupported');
  if (password == null) refuse('password-required');
  const total = locked.reduce((sum, part) => sum + part.size, 0);
  const rounds = locked.reduce((sum, part) => sum + part.iterations * Math.ceil(part.keyBytes / 20), 0);
  if (rounds > 4_000_000 || locked.some((part) => part.iterations > 1_000_000))
    refuse('office-decryption-limit');
  if (
    total > OFFICE_BYTES ||
    locked.some((part) => part.path.toLowerCase().endsWith('.xml') && part.size > OFFICE_PART_BYTES)
  )
    refuse('office-too-large-expanded');
  const utf8 = new TextEncoder().encode(password);
  for (const part of locked) {
    const encrypted = parts.get(part.path);
    if (!encrypted?.length || encrypted.length % 16 !== 0 || part.iv.length !== 16 || part.salt.length > 64)
      harmedLock();
    const key = deriveKeys(part.startHash(utf8), part.salt, part.keyBytes, part.iterations);
    const padded = aesDecrypt(key, encrypted, part.iv);
    const padding = padded.at(-1);
    const compressed = padded.subarray(0, padded.length - padding);
    const hash = part.checksum(compressed.subarray(0, 1024));
    if (
      padding < 1 ||
      padding > 16 ||
      !sameBytes(hash, part.expected)
    )
      refuse('password-incorrect');
    const content = plainPart(compressed, part.size);
    if (content.length !== part.size) harmedLock();
    parts.set(part.path, content);
  }
}
