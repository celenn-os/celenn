#!/usr/bin/env python3
"""Download the file Mozilla signed for one version of an add-on of ours
(addons.mozilla.org API v5), e.g. when a run of sign-firefox-theme.yml got
the version signed but stopped before keeping the file: Mozilla signs each
version only once.

Usage: amo-signed-file.py ADDON_ID VERSION OUTPUT.xpi
Needs WEB_EXT_API_KEY and WEB_EXT_API_SECRET (the JWT issuer and secret of
an API key of the account that owns the add-on).
"""
import base64
import hashlib
import hmac
import json
import os
import secrets
import sys
import time
import urllib.parse
import urllib.request

API = "https://addons.mozilla.org/api/v5"


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=")


def token():
    """A short-lived JWT, as addons.mozilla.org wants it."""
    now = int(time.time())
    header = b64(json.dumps({"alg": "HS256", "typ": "JWT"}).encode())
    payload = b64(json.dumps({
        "iss": os.environ["WEB_EXT_API_KEY"],
        "jti": secrets.token_hex(16),
        "iat": now,
        "exp": now + 60,
    }).encode())
    signing_input = header + b"." + payload
    signature = hmac.new(os.environ["WEB_EXT_API_SECRET"].encode(), signing_input,
                         hashlib.sha256).digest()
    return (signing_input + b"." + b64(signature)).decode()


def get(url):
    request = urllib.request.Request(url, headers={"Authorization": f"JWT {token()}"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    addon, version, output = sys.argv[1:]
    url = (f"{API}/addons/addon/{urllib.parse.quote(addon, safe='')}"
           f"/versions/v{urllib.parse.quote(version, safe='')}/")
    details = json.loads(get(url))
    file = details.get("file") or {}
    if file.get("status") != "public" or not file.get("url"):
        sys.exit(f"{addon} {version}: no signed file yet (file status {file.get('status')!r})")
    with open(output, "wb") as out:
        out.write(get(file["url"]))
    print(f"{addon} {version}: signed file downloaded to {output}")


if __name__ == "__main__":
    main()
