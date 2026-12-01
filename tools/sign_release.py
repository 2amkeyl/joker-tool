#!/usr/bin/env python3
"""Sign a release executable for the in-app updater.

The signature covers a small manifest (version + SHA-256 of the file), not the raw bytes, so a
validly signed old build cannot be re-labelled as a newer version and a swapped file cannot reuse
a signature. The manifest format must stay identical to `signed_message` in src/updater.rs.

    UPDATE_SIGNING_KEY=<base64 seed> python tools/sign_release.py --exe JokerTool.exe --version 2.0.1 --out JokerTool.exe.sig

Before signing, the script derives the public key from the secret and refuses to continue unless it
matches UPDATE_PUBLIC_KEY in src/updater.rs, so a release can never be signed with a key the app
would reject.
"""
import argparse
import base64
import hashlib
import os
import re
import sys
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

UPDATER_SOURCE = Path(__file__).resolve().parent.parent / "src" / "updater.rs"


def signed_message(version: str, sha256_hex: str) -> bytes:
    version = version.strip().lstrip("vV")
    return f"joker-tool-update-v1\nversion={version}\nsha256={sha256_hex}\n".encode()


def embedded_public_key(source: Path) -> str:
    match = re.search(r'const UPDATE_PUBLIC_KEY: &str = "([^"]*)";', source.read_text(encoding="utf-8"))
    if not match:
        sys.exit("error: UPDATE_PUBLIC_KEY constant not found in src/updater.rs")
    return match.group(1)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--exe", required=True, type=Path)
    parser.add_argument("--version", required=True, help="release version, with or without a leading v")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--updater-source", type=Path, default=UPDATER_SOURCE, help="file holding UPDATE_PUBLIC_KEY (default: src/updater.rs)")
    args = parser.parse_args()

    secret = os.environ.get("UPDATE_SIGNING_KEY", "").strip()
    if not secret:
        sys.exit("error: UPDATE_SIGNING_KEY is not set (create the GitHub secret, see tools/gen_signing_key.py)")
    try:
        key = Ed25519PrivateKey.from_private_bytes(base64.b64decode(secret, validate=True))
    except Exception:
        sys.exit("error: UPDATE_SIGNING_KEY is not a base64 Ed25519 seed")

    derived = base64.b64encode(key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)).decode()
    if derived != embedded_public_key(args.updater_source):
        sys.exit("error: the signing key does not match UPDATE_PUBLIC_KEY in src/updater.rs; refusing to sign")

    digest = hashlib.sha256(args.exe.read_bytes()).hexdigest()
    signature = key.sign(signed_message(args.version, digest))
    args.out.write_text(base64.b64encode(signature).decode() + "\n", encoding="ascii")
    print(f"signed {args.exe.name} v{args.version.lstrip('vV')} sha256={digest}")


if __name__ == "__main__":
    main()
