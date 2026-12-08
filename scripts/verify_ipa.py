#!/usr/bin/env python3
"""
CI verification gate for built Dopamine-S.ipa (rootless) and Dopamine-S-Roothide.ipa (roothide):
- Confirms Info.plist MinimumOSVersion == 15.0, UIDeviceFamily contains [1, 2] (iPhone + iPad),
  expected CFBundleIdentifier, CFBundleDisplayName, BGTaskSchedulerPermittedIdentifiers,
  CFBundleURLTypes, LSApplicationQueriesSchemes.
- Confirms all 9 upstream Dopamine 3.0.13 exploit frameworks are present inside Frameworks/.
- Confirms basebin.tar (and RootHide markers when --variant roothide) are preserved.
"""

import argparse
import plistlib
import sys
import zipfile
from pathlib import Path

REQUIRED_EXPLOITS = [
    "ClearSword.framework",
    "DarkSword.framework",
    "Titan.framework",
    "badRecovery.framework",
    "dmaFail.framework",
    "kfd.framework",
    "momentarius.framework",
    "multicast_bytecopy.framework",
    "weightBufs.framework",
]

EXPECTED = {
    "rootless": {
        "bundle_id": "com.hongson117.dopamines",
        "display_name": "Dopamine-S",
        "scheme": "dopamine-s",
        "bg_task": "com.hongson117.dopamines.apprefresh",
    },
    "roothide": {
        "bundle_id": "com.hongson117.dopamines-roothide",
        "display_name": "Dopamine-RH",
        "scheme": "dopamine-s-rh",
        "bg_task": "com.hongson117.dopamines-roothide.apprefresh",
    },
}


def main() -> int:
    ap = argparse.ArgumentParser(description="Verify built Dopamine-S / Dopamine-S-Roothide IPA")
    ap.add_argument("ipa", help="Path to .ipa file")
    ap.add_argument("--variant", choices=["rootless", "roothide"], default="rootless")
    args = ap.parse_args()

    exp = EXPECTED[args.variant]
    ipa = Path(args.ipa)
    if not ipa.is_file():
        print(f"ERROR: IPA not found: {ipa}", file=sys.stderr)
        return 1

    with zipfile.ZipFile(ipa, "r") as z:
        names = z.namelist()
        info_candidates = [
            n for n in names
            if n.startswith("Payload/") and n.endswith(".app/Info.plist") and n.count("/") == 2
        ]
        if len(info_candidates) != 1:
            print(f"ERROR: Expected 1 app Info.plist, found: {info_candidates}", file=sys.stderr)
            return 1

        app_prefix = info_candidates[0].rsplit("/", 1)[0] + "/"
        info = plistlib.loads(z.read(info_candidates[0]))

        assert info.get("CFBundleIdentifier") == exp["bundle_id"], f"Unexpected CFBundleIdentifier: {info.get('CFBundleIdentifier')}"
        assert info.get("CFBundleDisplayName") == exp["display_name"], f"Unexpected CFBundleDisplayName: {info.get('CFBundleDisplayName')}"
        min_os = str(info.get("MinimumOSVersion", ""))
        assert min_os.startswith("15.0"), f"MinimumOSVersion must be 15.0 for iPhone 8 Plus/iOS 15 support, got {min_os}"
        families = info.get("UIDeviceFamily", [])
        assert 1 in families and 2 in families, f"UIDeviceFamily must support iPhone(1) and iPad(2), got {families}"
        schemes = [s for u in info.get("CFBundleURLTypes", []) for s in u.get("CFBundleURLSchemes", [])]
        assert exp["scheme"] in schemes, f"Missing {exp['scheme']} URL scheme: {schemes}"
        queries = info.get("LSApplicationQueriesSchemes", [])
        assert "localdevvpn" in queries, f"Missing localdevvpn query scheme: {queries}"
        bg_ids = info.get("BGTaskSchedulerPermittedIdentifiers", [])
        assert exp["bg_task"] in bg_ids, f"Missing BGTask ID: {bg_ids}"

        for fw in REQUIRED_EXPLOITS:
            marker = f"{app_prefix}Frameworks/{fw}/Info.plist"
            assert marker in names, f"Missing exploit framework: {fw}"

        has_basebin = any(n.endswith("basebin.tar") for n in names)
        assert has_basebin, "Missing basebin.tar inside IPA"

        if args.variant == "roothide":
            for rh_file in ["Dopamine.roothide", "libroothider.dylib", "roothideapp.deb"]:
                assert f"{app_prefix}{rh_file}" in names, f"Missing RootHide artifact: {rh_file}"

    size_mb = ipa.stat().st_size / (1024 * 1024)
    print(
        f"[VERIFY OK] ({args.variant}) {ipa.name} ({size_mb:.2f} MB) · BundleID={info['CFBundleIdentifier']} · "
        f"MinOS={min_os} · DeviceFamily={families} · All {len(REQUIRED_EXPLOITS)} exploits + basebin.tar verified."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
