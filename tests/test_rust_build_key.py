import unittest

from scripts.rust_build_key import key

LOCK = """[[package]]
name = "own"
version = "{version}"
dependencies = ["url"]

[[package]]
name = "url"
version = "2.5.9"
source = "registry"
checksum = "{checksum}"
"""


class RustBuildKey(unittest.TestCase):
    def test_only_what_foreign_crates_are_built_from_changes_the_key(self):
        def of(version="0.0.0", checksum="a", root="", own="", rust="1.99.1", config=""):
            return key({
                "rust-toolchain.toml": rust, ".cargo/config.toml": config, "Cargo.lock": LOCK.format(version=version, checksum=checksum),
                "Cargo.toml": f"""[workspace.package]
version = "{version}"
[workspace.dependencies]
own = {{ path = "own", version = "{version}" }}
url = {{ version = "=2.5.9", features = ["std"] }}
{root}""",
                "own/Cargo.toml": f"""[package]
name = "own"
[dependencies]
url.workspace = true
{own}"""})

        for same in (dict(version="0.1.0"), dict(own='own = { workspace = true, features = ["tests"] }'),
                     dict(own='[dev-dependencies]\nurl = { workspace = true, features = ["std"] }'),
                     dict(own='[lints]\nworkspace = true'), dict(own='[features]\ntests = []')):
            self.assertEqual(of(**same), of(), same)
        for other in (dict(checksum="b"), dict(rust="2.0.0"), dict(config="[env]"), dict(root="[profile.dev]\ndebug = 0"),
                      dict(own='[dev-dependencies]\nurl = { workspace = true, features = ["serde"] }'),
                      dict(own='[build-dependencies]\ncc = "1"'), dict(own='[features]\ntests = ["url/serde"]'),
                      dict(own="[target.'cfg(unix)'.dependencies]\nlibc = \"1\""),
                      dict(root='[patch.crates-io]\nurl = { path = "url" }')):
            self.assertNotEqual(of(**other), of(), other)
