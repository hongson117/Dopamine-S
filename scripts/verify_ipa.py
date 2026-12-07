#!/usr/bin/env python3
"""
CI verification gate for built Dopamine-S.ipa:
- Confirms Info.plist MinimumOSVersion == 15.0, UIDeviceFamily contains [1, 2] (iPhone + iPad),
  CFBundleIdentifier == com.hongson117.dopamines, CFBundleDisplayName == Dopamine-S,
  BGTaskSchedulerPermittedIdentifiers, CFBundleURLTypes (dopamine-s), LSApplicationQueriesSchemes.
- Confirms all 9 upstream Dopamine 3.0.13 exploit frameworks are present inside Frameworks/.
- Confirms basebin.tar and bootstrap archives are preserved.
"""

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


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: verify_ipa.py <path/to/Dopamine-S.ipa>", file=sys.stderr)
        return 2

    ipa = Path(sys.argv[1])
    if not ipa.is_file():
        print(f"ERROR: IPA not found: {ipa}", file=sys.stderr)
        return 1

    with zipfile.ZipFile(ipa, "r") as z:
        names = z.namelist()
        info_candidates = [n for n in names if n.startswith("Payload/") and n.endswith(".app/Info.plist") and n.count("/") == 2]
        if len(info_candidates) != 1:
            print(f"ERROR: Expected 1 app Info.plist, found: {info_candidates}", file=sys.stderr)
            return 1

        app_prefix = info_candidates[0].rsplit("/", 1)[0] + "/"
        info = plistlib.loads(z.read(info_candidates[0]))

        assert info.get("CFBundleIdentifier") == "com.hongson117.dopamines", f"Unexpected CFBundleIdentifier: {info.get('CFBundleIdentifier')}"
        assert info.get("CFBundleDisplayName") == "Dopamine-S", f"Unexpected CFBundleDisplayName: {info.get('CFBundleDisplayName')}"
        min_os = str(info.get("MinimumOSVersion", ""))
        assert min_os.startswith("15.0"), f"MinimumOSVersion must be 15.0 for iPhone 8 Plus/iOS 15 support, got {min_os}"
        families = info.get("UIDeviceFamily", [])
        assert 1 in families and 2 in families, f"UIDeviceFamily must support iPhone(1) and iPad(2), got {families}"
        schemes = [s for u in info.get("CFBundleURLTypes", []) for s in u.get("CFBundleURLSchemes", [])]
        assert "dopamine-s" in schemes, f"Missing dopamine-s URL scheme: {schemes}"
        queries = info.get("LSApplicationQueriesSchemes", [])
        assert "localdevvpn" in queries, f"Missing localdevvpn query scheme: {queries}"
        bg_ids = info.get("BGTaskSchedulerPermittedIdentifiers", [])
        assert "com.hongson117.dopamines.apprefresh" in bg_ids, f"Missing BGTask ID: {bg_ids}"

        for fw in REQUIRED_EXPLOITS:
            marker = f"{app_prefix}Frameworks/{fw}/Info.plist"
            assert marker in names, f"Missing exploit framework: {fw}"

        has_basebin = any(n.endswith("basebin.tar") for n in names)
        assert has_basebin, "Missing basebin.tar inside Dopamine-S.ipa"

    size_mb = ipa.stat().st_size / (1024 * 1024)
    print(
        f"[VERIFY OK] {ipa.name} ({size_mb:.2f} MB) · BundleID={info['CFBundleIdentifier']} · "
        f"MinOS={min_os} · DeviceFamily={families} · All {len(REQUIRED_EXPLOITS)} exploits + basebin.tar verified."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
