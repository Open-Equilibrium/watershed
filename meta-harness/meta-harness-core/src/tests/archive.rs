use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Value, json};
use sha2::Digest;

use super::{Dir, put};
use crate::release::archive::{self, Contents};
use crate::release::testing::Keys;
use crate::util::hex;

const PLATFORM: &str = "linux-x64";
const ROOT: &str = "meta-harness-1.4.0-linux-x64";
const INFO: &str = "1.4.0\nlinux-x64\n";
const DAMAGED: usize = 400;

type Block = [u8; 512];

fn header(path: &str, kind: u8, mode: u32, size: usize) -> Block {
    let mut block = [0; 512];
    let (folder, name) = match path.len() {
        0..=100 => ("", path),
        _ => {
            let at = path[..path.len() - 1].rfind('/').unwrap();
            (&path[..at], &path[at + 1..])
        }
    };
    block[..name.len()].copy_from_slice(name.as_bytes());
    block[345..345 + folder.len()].copy_from_slice(folder.as_bytes());
    block[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
    block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    block[156] = kind;
    block[257..265].copy_from_slice(b"ustar\x0000");
    seal(&mut block);
    block
}

fn seal(block: &mut Block) {
    block[148..156].fill(b' ');
    let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
    block[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
}

#[derive(Clone)]
struct Tar {
    blocks: Vec<Block>,
    size: usize,
}

impl Tar {
    fn with(mut self, header: Block, content: &[u8]) -> Self {
        self.blocks.push(header);
        for part in content.chunks(512) {
            let mut block = [0; 512];
            block[..part.len()].copy_from_slice(part);
            self.blocks.push(block);
        }
        self.size += content.len();
        self
    }

    fn folder(self, path: &str) -> Self {
        self.with(header(&format!("{path}/"), b'5', 0o755, 0), b"")
    }

    fn file(self, path: &str, mode: u32, content: &[u8]) -> Self {
        self.with(header(path, b'0', mode, content.len()), content)
    }

    fn odd(self, path: &str, kind: u8) -> Self {
        self.with(header(path, kind, 0o644, 0), b"")
    }

    fn bytes(&self) -> Vec<u8> {
        [self.blocks.as_flattened(), &[0; 1024]].concat()
    }

    fn packed(&self) -> Vec<u8> {
        packed(&self.bytes())
    }
}

fn empty() -> Tar {
    Tar {
        blocks: Vec::new(),
        size: 0,
    }
}

fn named(info: &str) -> Tar {
    let info_file = format!("{ROOT}/bundle-info");
    empty()
        .folder(ROOT)
        .file(&info_file, 0o644, info.as_bytes())
}

fn good() -> Tar {
    let deep = format!("{ROOT}/lib/{}", "d".repeat(90));
    named(INFO)
        .folder(&format!("{ROOT}/bin"))
        .file(&format!("{ROOT}/bin/meta"), 0o755, &[b'm'; 1300])
        .folder(&format!("{ROOT}/lib"))
        .file(&format!("{ROOT}/lib/$_a+b@c 1.js"), 0o644, &[b'j'; 512])
        .folder(&deep)
        .file(&format!("{deep}/{}", "f".repeat(60)), 0o600, b"")
}

fn packed(tar: &[u8]) -> Vec<u8> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(tar).unwrap();
    gzip.finish().unwrap()
}

fn unpack(archive: &[u8], unpacked: usize, folder: &Path) -> Result<PathBuf, String> {
    let file = json!({
        "name": format!("{ROOT}.tar.gz"),
        "size": archive.len(),
        "unpacked": unpacked,
        "sha256": hex(&sha2::Sha256::digest(archive)),
    });
    release("1.4.0", json!({PLATFORM: file})).unpack(PLATFORM, &mut Cursor::new(archive), folder)
}

fn release(version: &str, files: Value) -> crate::release::ReleaseStatement {
    let statement = json!({
        "format": "watershed-release-1",
        "product": "meta-harness",
        "version": version,
        "api_version": 51,
        "files": files,
    });
    Keys::new().release(&statement).unwrap()
}

fn found(folder: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            assert!(kind.is_dir() || kind.is_file(), "{}", path.display());
            let name = path.strip_prefix(folder).unwrap().to_string_lossy();
            let content = kind.is_file().then(|| std::fs::read(&path).unwrap());
            found.insert(name.replace('\\', "/"), content);
            if kind.is_dir() {
                folders.push(path);
            }
        }
    }
    found
}

#[test]
fn a_whole_archive_is_unpacked_into_a_new_folder() {
    let dir = Dir::new();
    let archive = good();
    let bundle = unpack(&archive.packed(), archive.size, &dir.join("new")).unwrap();
    assert_eq!(bundle, dir.join("new").canonicalize().unwrap().join(ROOT));
    let deep = format!("lib/{}", "d".repeat(90));
    let expected = BTreeMap::from([
        ("bundle-info".to_owned(), Some(INFO.into())),
        ("bin".to_owned(), None),
        ("bin/meta".to_owned(), Some(vec![b'm'; 1300])),
        ("lib".to_owned(), None),
        ("lib/$_a+b@c 1.js".to_owned(), Some(vec![b'j'; 512])),
        (deep.clone(), None),
        (format!("{deep}/{}", "f".repeat(60)), Some(Vec::new())),
    ]);
    assert_eq!(found(&bundle), expected);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode();
        assert_ne!(mode(&bundle.join("bin/meta")) & 0o100, 0);
        assert_eq!(mode(&bundle.join("bundle-info")) & 0o111, 0);
        assert_eq!(mode(&dir.join("new")) & 0o777, 0o700);
    }
}

#[test]
fn an_archive_with_anything_but_plain_files_and_folders_is_refused() {
    let inside = format!("{ROOT}/x");
    let odd = |kind: u8| named(INFO).odd(&inside, kind);
    let at = |path: &str| named(INFO).file(path, 0o644, b"");
    let changed = |change: fn(&mut Block)| {
        let mut block = header(&inside, b'0', 0o644, 0);
        change(&mut block);
        seal(&mut block);
        named(INFO).with(block, b"")
    };
    let mut unsealed = header(&inside, b'0', 0o644, 0);
    unsealed[0] ^= 1;
    let mut cases = vec![
        (odd(b'1'), "is a link"),
        (odd(b'2'), "is a link"),
        (odd(b'3'), "is a device"),
        (odd(b'4'), "is a device"),
        (odd(b'6'), "is a pipe"),
        (named(INFO).file(&inside, 0o4755, b""), "special rights"),
        (
            named(INFO)
                .file(&inside, 0o644, b"")
                .file(&inside, 0o644, b""),
            "is there twice",
        ),
        (
            at(&inside).file(&format!("{ROOT}/X"), 0o644, b""),
            "only in case",
        ),
        (at(&format!("{ROOT}/no/x")), "came before it"),
        (at(&format!("{inside}/")), "not allowed"),
        (at("other"), "lies outside"),
        (named(INFO).folder("other"), "lies outside"),
        (empty().file(ROOT, 0o644, b""), "came before it"),
        (named(INFO).with(unsealed, b""), "damaged entry"),
        (changed(|block| block[263] = b'1'), "damaged entry"),
        (changed(|block| block[157] = b'x'), "damaged entry"),
        (changed(|block| block[99] = b'x'), "damaged entry"),
        (changed(|block| block[124] = 0x80), "damaged entry"),
        (changed(|block| block[100] = b'9'), "damaged entry"),
        (changed(|block| block[0] = 0xff), "damaged entry"),
        (
            named(INFO).with(header(&inside, b'5', 0o755, 3), b""),
            "damaged entry",
        ),
        (
            named(INFO).with(header(&inside, b'0', 0o644, 3), &[b'a'; 512]),
            "between or after",
        ),
        (named("1.5.0\nlinux-x64\n"), "bundle-info"),
        (named("1.4.0\nwin32-x64\n"), "bundle-info"),
        (named(&format!("{INFO}more")), "bundle-info"),
        (empty().folder(ROOT), "bundle-info"),
        (
            empty()
                .folder(ROOT)
                .file(&format!("{ROOT}/Bundle-Info"), 0o644, INFO.as_bytes()),
            "bundle-info",
        ),
        (empty(), "bundle-info"),
    ];
    for kind in [0, b'7', b'S', b'x', b'g', b'L', b'K'] {
        cases.push((odd(kind), "neither a file nor a folder"));
    }
    for name in [
        "..", ".", "", "a\\b", "c:", "a*", "what?", "a\"b", "a<b", "a>b", "a|b", "a\tb", "a\u{7f}",
        "end.", "end ", "nul", "Aux.js", "com1", "con .txt", "CONIN$", "../x", "ä",
    ] {
        cases.push((at(&format!("{ROOT}/{name}")), "not allowed"));
    }
    for path in ["/etc/x", "../x", "./x", "a/../../x"] {
        cases.push((at(path), "not allowed"));
    }
    for (tar, why) in cases {
        let dir = Dir::new();
        let refused = unpack(&tar.packed(), tar.size, &dir.join("new")).unwrap_err();
        assert!(refused.contains(why), "{why}: {refused}");
        assert_eq!(found(&dir), BTreeMap::new(), "{why}");
    }
}

#[test]
fn an_archive_of_another_size_or_with_another_end_is_refused() {
    let (tar, size) = (good().bytes(), good().size);
    let whole = packed(&tar);
    let after = |more: &[u8]| packed(&[&tar, more].concat());
    let short = |less: usize| packed(&tar[..tar.len() - less]);
    let mut bad_sum = whole.clone();
    let at = bad_sum.len() - 8;
    bad_sum[at] ^= 1;
    let long = after(&vec![0; 64 * 1024 - 511]);
    let cases = [
        (whole.clone(), size - 1, "more than was signed"),
        (whole.clone(), size + 1, "less than was signed"),
        (short(1024), size, "too early"),
        (short(513), size, "too early"),
        (short(512), size, "too early"),
        (short(1536), size, "too early"),
        (after(b"x"), size, "between or after"),
        (after(&good().bytes()), size, "between or after"),
        (long[..long.len() - 8].to_vec(), size, "after its end"),
        (long, size, "after its end"),
        (after(&vec![0; 64 * 1024 * 1024]), size, "after its end"),
        ([&whole[..], b"x"].concat(), size, "after its end"),
        ([&whole[..], &whole].concat(), size, "after its end"),
        (whole[..whole.len() - 1].to_vec(), size, "too early"),
        (whole[..40].to_vec(), size, "too early"),
        (bad_sum, size, "could not be read"),
        (tar.clone(), size, "could not be read"),
        (Vec::new(), size, "too early"),
    ];
    for (archive, unpacked, why) in cases {
        let dir = Dir::new();
        let refused = unpack(&archive, unpacked, &dir.join("new")).unwrap_err();
        assert!(refused.contains(why), "{why}: {refused}");
        assert_eq!(found(&dir), BTreeMap::new(), "{why}");
    }
    for filling in [0, 512, 9 * 1024] {
        let dir = Dir::new();
        let archive = after(&vec![0; filling]);
        unpack(&archive, size, &dir.join("new")).unwrap();
    }
}

#[test]
fn an_archive_with_too_many_entries_is_refused() {
    let archive = good();
    let entries = 8;
    for (most_entries, fits) in [(entries, true), (entries - 1, false)] {
        let dir = Dir::new();
        let contents = Contents {
            root: ROOT.to_owned(),
            info: INFO.to_owned(),
            size: archive.size as u64,
            most_entries,
        };
        let unpacked = archive::unpack(&archive.packed()[..], &dir.join("new"), &contents);
        assert_eq!(unpacked.is_ok(), fits, "{unpacked:?}");
        assert_eq!(dir.join("new").exists(), fits);
    }
}

#[test]
fn only_the_released_bytes_are_unpacked_from_their_start() {
    let dir = Dir::new();
    let archive = good().packed();
    let folder = dir.join("new");
    let file = |size: usize, bytes: &[u8]| {
        json!({
            "name": "x",
            "size": size,
            "unpacked": good().size,
            "sha256": hex(&sha2::Sha256::digest(bytes)),
        })
    };
    let size = archive.len();
    for file in [
        file(size, b"other"),
        file(size - 1, &archive),
        file(size + 1, &archive),
    ] {
        let other = release("1.4.0", json!({PLATFORM: file}));
        let refused = other.unpack(PLATFORM, &mut Cursor::new(&archive), &folder);
        assert!(refused.unwrap_err().contains("not the file"));
        assert!(!folder.exists());
    }
    let mut half_read = Cursor::new(&archive);
    half_read.set_position(20);
    let release = release("1.4.0", json!({PLATFORM: file(size, &archive)}));
    release.unpack(PLATFORM, &mut half_read, &folder).unwrap();
}

#[test]
fn a_folder_that_is_there_already_is_neither_used_nor_removed() {
    let dir = Dir::new();
    let archive = good();
    put(dir.join("new/kept"), "kept");
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("away"), dir.join("link")).unwrap();
    for name in [
        "new",
        #[cfg(unix)]
        "link",
    ] {
        let refused = unpack(&archive.packed(), archive.size, &dir.join(name));
        assert!(refused.unwrap_err().contains("Could not create"));
    }
    assert_eq!(super::read(&dir.join("new/kept")), "kept");
    assert!(!dir.join("away").exists());
}

#[cfg(unix)]
struct Locks<'a>(&'a Path);

#[cfg(unix)]
impl std::io::Read for Locks<'_> {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o500))?;
        Err(std::io::Error::other("the disk is gone"))
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_could_not_be_removed_is_named_beside_the_failure() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new();
    let parent = dir.join("parent");
    std::fs::create_dir(&parent).unwrap();
    let folder = parent.join("new");
    let contents = Contents {
        root: ROOT.to_owned(),
        info: INFO.to_owned(),
        size: 0,
        most_entries: 1,
    };
    let refused = archive::unpack(Locks(&parent), &folder, &contents).unwrap_err();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(refused.contains("the disk is gone"), "{refused}");
    let left = format!("{} could not be removed", folder.display());
    assert!(refused.contains(&left), "{refused}");
}

#[cfg(unix)]
#[test]
fn a_linked_parent_leads_to_one_new_folder_and_nowhere_else() {
    let dir = Dir::new();
    std::fs::create_dir(dir.join("real")).unwrap();
    std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
    let archive = good();
    let bundle = unpack(&archive.packed(), archive.size, &dir.join("link/new")).unwrap();
    let real = dir.join("real").canonicalize().unwrap();
    assert_eq!(bundle, real.join("new").join(ROOT));
    let refused = named(INFO).odd(&format!("{ROOT}/x"), b'2');
    let refused = unpack(&refused.packed(), refused.size, &dir.join("link/other"));
    assert!(refused.is_err());
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 1);
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((mixed ^ (mixed >> 31)) % limit as u64).unwrap()
    }

    fn of<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.below(all.len())]
    }
}

fn damage(tar: &mut Vec<Block>, dice: &mut Dice, outside: &str) {
    let at = dice.below(tar.len());
    let near = format!("{ROOT}/../../stolen");
    match dice.below(8) {
        0 => {
            tar.remove(at);
        }
        1 => tar.insert(at, tar[dice.below(tar.len())]),
        2 => {
            let other = dice.below(tar.len());
            tar.swap(at, other);
        }
        3 => {
            let byte = dice.below(512);
            tar[at][byte] ^= 1 << dice.below(8);
        }
        4 => {
            let byte = dice.below(512);
            tar[at][byte] ^= 1 << dice.below(8);
            seal(&mut tar[at]);
        }
        5 => {
            let path = dice.of(&[outside, &near, "../stolen", "/stolen", ROOT, "a"]);
            let kind = *dice.of(&[&b'0', &b'5', &b'2', &b'1']);
            tar[at] = header(path, kind, 0o755, 0);
        }
        6 => {
            let size = dice.of(&["00000000000", "00000000001", "00000001000", "77777777777"]);
            tar[at][124..135].copy_from_slice(size.as_bytes());
            seal(&mut tar[at]);
        }
        _ => {
            let kind = *dice.of(&[&b'0', &b'1', &b'2', &b'5', &b'L', &b'x']);
            tar[at][156] = kind;
            seal(&mut tar[at]);
        }
    }
}

#[test]
fn a_damaged_archive_leaves_nothing_and_never_reaches_outside_its_folder() {
    let (mut refused, mut unpacked) = (0, 0);
    let dir = Dir::new();
    put(dir.join("beside/kept"), "kept");
    let before = found(&dir);
    let stolen = dir.join("stolen").to_string_lossy().into_owned();
    let outside = stolen.get(..100).unwrap_or(&stolen);
    let folder = dir.join("new");
    for seed in 0..DAMAGED {
        let mut dice = Dice(seed as u64);
        let mut tar = good();
        tar = tar.file(&format!("{ROOT}/last"), 0o644, &[b'l'; 700]);
        let packed = if dice.below(4) == 0 {
            let mut packed = tar.packed();
            for _ in 0..=dice.below(3) {
                let at = dice.below(packed.len());
                packed[at] ^= 1 << dice.below(8);
            }
            packed
        } else {
            for _ in 0..=dice.below(3) {
                damage(&mut tar.blocks, &mut dice, outside);
            }
            tar.packed()
        };
        if unpack(&packed, tar.size, &folder).is_ok() {
            unpacked += 1;
            let files = found(&folder);
            let size: usize = files.values().flatten().map(Vec::len).sum();
            assert_eq!(size, tar.size, "seed {seed}");
            assert!(files.keys().all(|name| name.starts_with(ROOT)));
            std::fs::remove_dir_all(&folder).unwrap();
        } else {
            refused += 1;
        }
        assert_eq!(found(&dir), before, "seed {seed}");
        assert!(!Path::new("/stolen").exists());
    }
    assert!(
        refused > DAMAGED / 2 && unpacked > 0,
        "{refused}, {unpacked}"
    );
}

#[test]
fn what_the_packaging_writes_is_what_an_update_reads() {
    let dir = Dir::new();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in ["meta", "launcher", "liq"] {
        put(dir.join(name), name);
    }
    for platform in ["darwin-arm64", "linux-x64", "win32-x64"] {
        let t3 = dir.join(format!("t3-{}-{platform}", crate::t3_version()));
        let deep = ["a", "b"].map(|part| part.repeat(40)).join("/");
        put(t3.join(&deep).join("c".repeat(90)), "deep");
        put(t3.join("t3"), "t3");
        put(t3.join("t3.exe"), "t3.exe");
        let output = dir.join(platform);
        let mut packaging = std::process::Command::new("node");
        packaging.arg(repository.join("scripts/package-meta-harness.mjs"));
        for name in ["meta", "launcher", "liq"] {
            packaging.arg(format!("--{name}")).arg(dir.join(name));
        }
        packaging
            .arg("--t3")
            .arg(&t3)
            .args(["--platform", platform]);
        let ran = packaging.arg("--output").arg(&output).output().unwrap();
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success(), "{said}");
        let files = super::read(&output.join("release-file.json"));
        let files: Value = serde_json::from_str(&files).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let name = files[platform]["name"].as_str().unwrap();
        let mut archive = std::fs::File::open(output.join(name)).unwrap();
        let release = release(version, files);
        let folder = dir.join(format!("new-{platform}"));
        let bundle = release.unpack(platform, &mut archive, &folder).unwrap();
        let lib = format!("lib/meta-harness/t3-{}-{platform}", crate::t3_version());
        let files = found(&bundle);
        let read = |path: &str| files[path].as_deref();
        for t3 in ["t3", "t3.exe"] {
            assert_eq!(read(&format!("{lib}/{t3}")), Some(t3.as_bytes()));
        }
        let suffix = if platform == "win32-x64" { ".exe" } else { "" };
        for (program, given) in [
            ("meta", "meta"),
            ("meta-launcher", "launcher"),
            ("liq", "liq"),
        ] {
            let packed = read(&format!("bin/{program}{suffix}"));
            assert_eq!(packed, Some(given.as_bytes()), "{program} on {platform}");
        }
        let deep = format!("{lib}/{deep}/{}", "c".repeat(90));
        assert_eq!(read(&deep), Some(&b"deep"[..]));
        let info = format!("{version}\n{platform}\n");
        assert_eq!(read("bundle-info"), Some(info.as_bytes()));
    }
}
