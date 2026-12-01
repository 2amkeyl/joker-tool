#!/usr/bin/env python3
"""Generate the Ed25519 key pair used to sign Joker Tool releases.

Run once, on your own machine:

    pip install cryptography
    python tools/gen_signing_key.py

* PRIVATE value -> GitHub: Settings > Secrets and variables > Actions > New repository secret,
  named UPDATE_SIGNING_KEY. Never commit it and never paste it anywhere else.
* PUBLIC value  -> the UPDATE_PUBLIC_KEY constant in src/updater.rs (safe to commit).

Losing the private key means existing installs can no longer update automatically, so keep a
backup in a password manager.
"""
import base64

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, NoEncryption, PrivateFormat, PublicFormat


def main() -> None:
    key = Ed25519PrivateKey.generate()
    seed = key.private_bytes(Encoding.Raw, PrivateFormat.Raw, NoEncryption())
    public = key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)
    print("PRIVATE (GitHub secret UPDATE_SIGNING_KEY, keep it secret):")
    print(base64.b64encode(seed).decode())
    print()
    print("PUBLIC (paste into UPDATE_PUBLIC_KEY in src/updater.rs):")
    print(base64.b64encode(public).decode())


if __name__ == "__main__":
    main()
