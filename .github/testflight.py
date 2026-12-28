#!/usr/bin/env python3
"""Signs the app for the App Store and uploads it to TestFlight, on a Mac of GitHub's.

  --check           whether the keys, the profile and the app at App Store Connect are right, before building
  <Surco.app> <n>   signs that app, which Apple.sh --iphone --unsigned built as build n, uploads it, waits for Apple to
                    process it, and gives it to the internal testers
"""

import base64
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

BUNDLE = "io.github.niiihuel.surco.music"
NAMES = ("IOS_DISTRIBUTION_P12_BASE64", "IOS_DISTRIBUTION_P12_PASSWORD", "IOS_APP_STORE_PROFILE_BASE64", "APPLE_TEAM_ID",
         "APP_STORE_CONNECT_KEY_ID", "APP_STORE_CONNECT_ISSUER_ID", "APP_STORE_CONNECT_PRIVATE_KEY_BASE64")
SECRET = {name: os.environ.pop(name, "").strip() for name in NAMES}
hidden = [value for value in SECRET.values() if value]


def run(what, *command, data=None, check=True, show=False):
    """What it prints is only shown when asked, and without the secrets: anyone can read these logs."""
    print(what, flush=True)
    done = subprocess.run(command, input=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=1800)
    text = done.stdout.decode(errors="replace")
    for value in sorted(hidden, key=len, reverse=True):
        text = text.replace(value, "***")
    if show or (check and done.returncode and command[0] != "security"):
        print(text, flush=True)
    if check and done.returncode:
        raise SystemExit(f"{what}: failed ({done.returncode})")
    return done.stdout


def signature(der):
    """OpenSSL's two numbers, in the 64 bytes that a token has them in."""
    result, at = b"", 2
    for _ in range(2):
        size = der[at + 1]
        result += int.from_bytes(der[at + 2:at + 2 + size], "big").to_bytes(32, "big")
        at += 2 + size
    return result


def apple(key, path, body=None):
    """A call to App Store Connect."""
    def encode(value):
        return base64.urlsafe_b64encode(value).rstrip(b"=")
    now = int(time.time())
    parts = ({"alg": "ES256", "kid": SECRET["APP_STORE_CONNECT_KEY_ID"], "typ": "JWT"},
             {"iss": SECRET["APP_STORE_CONNECT_ISSUER_ID"], "iat": now - 5, "exp": now + 300, "aud": "appstoreconnect-v1"})
    message = b".".join(encode(json.dumps(part).encode()) for part in parts)
    signed = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key], input=message, capture_output=True, check=True)
    token = (message + b"." + encode(signature(signed.stdout))).decode()
    request = Request("https://api.appstoreconnect.apple.com" + path, data=body and json.dumps(body).encode(),
                      headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
    try:
        with urlopen(request, timeout=30) as answer:
            return json.loads(answer.read() or b"null")
    except HTTPError as error:
        reasons = json.loads(error.read() or b"{}").get("errors", [])
        why = "; ".join(reason.get("detail") or reason.get("title", "") for reason in reasons)
        raise SystemExit(f"App Store Connect said {error.code} to {path.split('?')[0]}: {why}") from None


def read_profile(path):
    profile = plistlib.loads(run("Read the profile", "security", "cms", "-D", "-i", str(path)))
    hidden.extend([profile["UUID"], profile["Name"]])
    rights = profile["Entitlements"]
    if profile["ExpirationDate"].replace(tzinfo=timezone.utc) <= datetime.now(timezone.utc):
        raise SystemExit("The profile has expired")
    if rights["application-identifier"].split(".", 1)[1] != BUNDLE or not rights.get("beta-reports-active"):
        raise SystemExit(f"The profile is not one of the App Store for {BUNDLE}")
    return profile


def sign(app, folder, profile):
    """With a keychain that is only for this."""
    keychain, word = str(folder / "signing.keychain-db"), base64.urlsafe_b64encode(os.urandom(32)).decode()
    before = shlex.split(run("Read the keychains", "security", "list-keychains", "-d", "user").decode())
    run("Create a keychain", "security", "create-keychain", "-p", word, keychain)
    try:
        run("Keep it open", "security", "set-keychain-settings", "-lut", "21600", keychain)
        run("Open it", "security", "unlock-keychain", "-p", word, keychain)
        run("Import the certificate", "security", "import", str(folder / "certificate.p12"), "-P",
            SECRET["IOS_DISTRIBUTION_P12_PASSWORD"], "-f", "pkcs12", "-k", keychain, "-T", "/usr/bin/codesign")
        run("Let codesign use it", "security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s", "-k", word, keychain)
        run("Look in it", "security", "list-keychains", "-d", "user", "-s", keychain, *before)
        found = run("Find the identity", "security", "find-identity", "-v", "-p", "codesigning", keychain).decode()
        known = {hashlib.sha1(one).hexdigest().upper() for one in profile["DeveloperCertificates"]}
        identity = next((one for one in re.findall(r"\b[0-9A-F]{40}\b", found) if one in known), None)
        if not identity:
            raise SystemExit("The certificate is not the one of the profile")
        shutil.copyfile(folder / "profile.mobileprovision", app / "embedded.mobileprovision")
        given = profile["Entitlements"]
        rights = {name: given[name] for name in ("application-identifier", "com.apple.developer.team-identifier",
                                                 "beta-reports-active", "get-task-allow")}
        (folder / "rights.plist").write_bytes(plistlib.dumps(rights))
        run("Sign", "codesign", "--force", "--sign", identity, "--keychain", keychain, "--entitlements",
            str(folder / "rights.plist"), str(app))
        run("Check the signature", "codesign", "--verify", "--strict", str(app))
    finally:
        run("Leave the keychains as they were", "security", "list-keychains", "-d", "user", "-s", *before, check=False)
        run("Delete the keychain", "security", "delete-keychain", keychain, check=False)


def deliver(key, app, version, build):
    """Once Apple is done with it, to every group of internal testers that does not get all of them by itself."""
    query = urlencode({"filter[app]": app, "filter[version]": build, "filter[preReleaseVersion.version]": version})
    for _ in range(60):
        builds = apple(key, "/v1/builds?" + query)["data"]
        state = builds[0]["attributes"]["processingState"] if builds else "not there yet"
        print(f"{version} ({build}): {state}", flush=True)
        if state == "VALID":
            break
        if state in ("FAILED", "INVALID"):
            raise SystemExit("Apple refused it")
        time.sleep(30)
    else:
        raise SystemExit("Apple is not done after half an hour: add it to a group at App Store Connect")
    groups = apple(key, "/v1/betaGroups?" + urlencode({"filter[app]": app, "filter[isInternalGroup]": "true"}))["data"]
    for group in groups:
        if not group["attributes"].get("hasAccessToAllBuilds"):
            apple(key, f"/v1/betaGroups/{group['id']}/relationships/builds", {"data": [{"type": "builds", "id": builds[0]["id"]}]})
    print(f"{version} ({build}) is with {len(groups)} groups of internal testers", flush=True)


def main(arguments):
    missing = [name for name, value in SECRET.items() if not value]
    if missing:
        raise SystemExit("Missing secrets: " + ", ".join(missing))
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        folder = Path(directory)
        key = folder / f"AuthKey_{SECRET['APP_STORE_CONNECT_KEY_ID']}.p8"
        for path, name in ((folder / "certificate.p12", "IOS_DISTRIBUTION_P12_BASE64"),
                           (folder / "profile.mobileprovision", "IOS_APP_STORE_PROFILE_BASE64"),
                           (key, "APP_STORE_CONNECT_PRIVATE_KEY_BASE64")):
            path.write_bytes(base64.b64decode(SECRET[name]))
        profile = read_profile(folder / "profile.mobileprovision")
        record = apple(key, "/v1/apps?" + urlencode({"filter[bundleId]": BUNDLE}))["data"]
        record = next((one["id"] for one in record if one["attributes"]["bundleId"] == BUNDLE), None)
        if not record:
            raise SystemExit(f"App Store Connect has no app {BUNDLE}")
        print("The keys, the profile and the app are right", flush=True)
        if arguments == ["--check"]:
            return
        built, build = Path(arguments[0]), arguments[1]
        info = plistlib.loads((built / "Info.plist").read_bytes())
        if info["CFBundleVersion"] != build or not (built / "Assets.car").is_file():
            raise SystemExit("The app has another number, or no icon")
        app = folder / "Payload" / built.name
        shutil.copytree(built, app, symlinks=True)
        app.chmod(0o755)
        sign(app, folder, profile)
        package = str(folder / "Surco.ipa")
        run("Pack", "ditto", "-c", "-k", "--keepParent", str(app.parent), package)
        os.environ["API_PRIVATE_KEYS_DIR"] = directory
        keys = ("-f", package, "-t", "ios", "--apiKey", SECRET["APP_STORE_CONNECT_KEY_ID"], "--apiIssuer",
                SECRET["APP_STORE_CONNECT_ISSUER_ID"])
        run("Ask Apple whether it is right", "xcrun", "altool", "--validate-app", *keys, show=True)
        run("Upload", "xcrun", "altool", "--upload-app", *keys, show=True)
        deliver(key, record, info["CFBundleShortVersionString"], build)


if __name__ == "__main__":
    main(sys.argv[1:])
