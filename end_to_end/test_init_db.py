from .helper import diaria, vault, Vault


def test_init_creates_a_vault(diaria, vault: Vault):
    """`diaria init` (run by the `vault` fixture) must lay down a complete v2
    vault: the three key files, a version-2 manifest, and the entries dir."""
    assert (vault.dir / "key.key").is_file()
    assert (vault.dir / "key.pub").is_file()
    assert (vault.dir / "key.sym").is_file()
    assert (vault.dir / "manifest.toml").is_file()
    assert "version = 2" in (vault.dir / "manifest.toml").read_text(encoding="utf-8")
    assert not (vault.dir / "key.v1.key").exists()
    assert not (vault.dir / "key.v1.pub").exists()
    assert vault.entries.is_dir()
