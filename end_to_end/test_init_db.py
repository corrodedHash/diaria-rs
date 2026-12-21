from .helper import diaria, vault, Vault


def test_init_creates_a_vault(diaria, vault: Vault):
    """`diaria init` (run by the `vault` fixture) must lay down a complete v2
    vault: the v2 keypair, symmetric key, version-2 manifest, and entries dir."""
    assert (vault.dir / "key.v2.key").is_file()
    assert (vault.dir / "key.v2.pub").is_file()
    assert (vault.dir / "key.sym").is_file()
    assert (vault.dir / "manifest.toml").is_file()
    assert "version = 2" in (vault.dir / "manifest.toml").read_text(encoding="utf-8")
    assert not (vault.dir / "key.key").exists()
    assert not (vault.dir / "key.pub").exists()
    assert vault.entries.is_dir()
