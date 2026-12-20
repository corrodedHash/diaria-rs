import os
import shutil
import subprocess
from pathlib import Path

from .helper import diaria

VAULT_PASSWORD = "password"


def _v1_vault(tmp_path: Path) -> Path:
    src = Path(__file__).parent / "entry_data_v1"
    vault = tmp_path / "diaria"
    shutil.copytree(src, vault)
    return vault


def _env(tmp_path: Path, password: str = VAULT_PASSWORD) -> dict[str, str]:
    return {
        **os.environ,
        "XDG_DATA_HOME": str(tmp_path),
        "DIARIA_PASSWORD": password,
    }


def test_migrate_v1_vault_preserves_and_reads_entries(diaria: Path, tmp_path: Path):
    """A v1 vault can be migrated to v2: old keys are preserved under key.v1.*,
    existing v1 entries still decode, and new entries are written as v2."""
    vault = _v1_vault(tmp_path)
    env = _env(tmp_path)

    status_before = subprocess.run(
        [diaria, "status"],
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    ).stdout
    assert "Vault format version: 1" in status_before
    assert "diaria migrate" in status_before

    result = subprocess.run(
        [diaria, "migrate"],
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    )
    assert "version 2" in result.stdout

    assert "version = 2" in (vault / "manifest.toml").read_text(encoding="utf-8")
    assert (vault / "key.v1.key").is_file()
    assert (vault / "key.v1.pub").is_file()
    assert (vault / "key.v1.pub").read_bytes() == (
        Path(__file__).parent / "entry_data_v1" / "key.pub"
    ).read_bytes()

    # Old entries still decode through the preserved v1 key.
    old_output = subprocess.run(
        [diaria, "read", vault / "entries" / "eternal.diaria"],
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    ).stdout
    assert old_output.strip() == "Eons... pass like days"
    assert (vault / "entries" / "eternal.diaria").read_bytes()[:7] == b"DIARIA\x01"

    # New entries use v2.
    entry_file = tmp_path / "new_entry.txt"
    entry_file.write_text("a post-quantum entry", encoding="utf-8")
    subprocess.run(
        [diaria, "add", "--input", entry_file],
        env=env,
        check=True,
    )
    new_entries = [
        p
        for p in (vault / "entries").glob("*.diaria")
        if p.name not in ("eternal.diaria", "long.diaria")
    ]
    [new_entry] = new_entries
    assert new_entry.read_bytes()[:7] == b"DIARIA\x02"
    new_output = subprocess.run(
        [diaria, "read", new_entry],
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    ).stdout
    assert new_output.strip() == "a post-quantum entry"

    # Migration is idempotent.
    again = subprocess.run(
        [diaria, "migrate"],
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    ).stdout
    assert "already at format version 2" in again


def test_migrate_wrong_password_leaves_vault_untouched(diaria: Path, tmp_path: Path):
    vault = _v1_vault(tmp_path)
    before_keys = (vault / "key.key").read_bytes()
    before_manifest = (vault / "manifest.toml").read_bytes()

    result = subprocess.run(
        [diaria, "migrate"],
        env=_env(tmp_path, "wrong-password"),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        encoding="utf-8",
    )
    assert result.returncode != 0
    assert "failed to decrypt the private key" in result.stderr
    assert (vault / "manifest.toml").read_bytes() == before_manifest
    assert (vault / "key.key").read_bytes() == before_keys
    assert not (vault / "key.v1.key").exists()
