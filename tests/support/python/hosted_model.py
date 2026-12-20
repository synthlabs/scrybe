"""Prepare the exact hosted English model for cross-platform cutover tests."""

import hashlib
import json
import shutil
import tempfile
from compression import zstd
from pathlib import Path
from urllib.request import Request, urlopen

from .processes import ROOT

ORIGIN = "https://models.jerod.me"
CATALOG_SHA256 = "1f5264fe4dca9b733c6fd453dfab1edff32381dde711f71cc71f5430c117ff72"
PACK_ID = "nemotron-en-0.6b-160ms-int8"
PACK_VERSION = "2026-04-25"
DESTINATION = ROOT / "target/test-fixtures/inference/hosted-model"
CATALOG_REPORT = ROOT / "target/test-results/inference-model/catalog.json"
FILENAMES = {
    "decoder.int8.onnx",
    "encoder.int8.onnx",
    "joiner.int8.onnx",
    "LICENSE.txt",
    "NOTICE.txt",
    "pack.json",
    "tokens.txt",
}


def fetch(url):
    version = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))["version"]
    headers = {"Accept-Encoding": "identity", "User-Agent": f"scrybe/{version}"}
    return urlopen(Request(url, headers=headers), timeout=120)


def verify_file(path, size, sha256):
    if path.stat().st_size != size:
        raise RuntimeError(f"Size mismatch for {path.name}")
    with path.open("rb") as source:
        actual = hashlib.file_digest(source, "sha256").hexdigest()
    if actual != sha256:
        raise RuntimeError(f"SHA-256 mismatch for {path.name}: {actual} != {sha256}")


def pinned_files():
    with fetch(f"{ORIGIN}/snapshots/{CATALOG_SHA256}/catalog.json") as response:
        raw = response.read(4 * 1024 * 1024 + 1)
    if hashlib.sha256(raw).hexdigest() != CATALOG_SHA256:
        raise RuntimeError("Catalog SHA-256 mismatch")

    CATALOG_REPORT.parent.mkdir(parents=True, exist_ok=True)
    CATALOG_REPORT.write_bytes(raw)
    catalog = json.loads(raw)
    if catalog["schema_version"] != 1 or catalog["kind"] != "transcription":
        raise RuntimeError("Unexpected transcription catalog schema")

    packs = [
        pack for pack in catalog["models"]
        if pack["language"] == "en"
        and pack["engine"] == "sherpa-onnx"
        and pack["selection"]["default_for_language"]
    ]
    if len(packs) != 1 or packs[0]["id"] != PACK_ID or packs[0]["version"] != PACK_VERSION:
        raise RuntimeError("Unexpected default English model in pinned catalog")
    files = packs[0]["files"]
    if len(files) != len(FILENAMES) or {file["filename"] for file in files} != FILENAMES:
        raise RuntimeError("Unexpected model file list")

    return files


def prepare_model():
    files = pinned_files()
    if DESTINATION.is_dir():
        for file in files:
            verify_file(DESTINATION / file["filename"], file["decompressed_size"], file["decompressed_sha256"])
        return

    DESTINATION.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DESTINATION.parent) as temporary:
        staging = Path(temporary) / "model"
        staging.mkdir()
        for file in files:
            filename = file["filename"]
            url = f"{ORIGIN}/objects/sha256/{file['sha256']}.zst"
            if file["url"] != url:
                raise RuntimeError(f"Unexpected object URL for {filename}")
            compressed = Path(temporary) / f"{filename}.zst"
            print(f"Downloading {filename}", flush=True)
            with fetch(url) as response, compressed.open("wb") as output:
                shutil.copyfileobj(response, output, length=1024 * 1024)
            verify_file(compressed, file["size"], file["sha256"])
            extracted = staging / filename
            with zstd.open(compressed, "rb") as source, extracted.open("wb") as output:
                shutil.copyfileobj(source, output, length=1024 * 1024)
            verify_file(extracted, file["decompressed_size"], file["decompressed_sha256"])
            compressed.unlink()
        staging.rename(DESTINATION)


if __name__ == "__main__":
    prepare_model()
    print(f"Verified {PACK_ID} {PACK_VERSION} at {DESTINATION}")
