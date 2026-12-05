# SPDX-License-Identifier: Apache-2.0
"""Check the assembled release APK before publication."""
import re
import sys
from zipfile import ZipFile

with ZipFile(sys.argv[1]) as apk:
    for name in ("LICENSE", "NOTICE", "THIRD-PARTY-NOTICES.txt", "licenses/MPL-2.0.txt",
                 "licenses/CC-BY-4.0.txt", "licenses/BSD-3-Clause.txt"):
        if not apk.read("assets/" + name).strip():
            sys.exit("Empty APK notice: " + name)
    offer = apk.read("assets/SOURCE-OFFER.txt").decode()
    if "github.com/vku-open-source-2026/SynapseCitySOS/tree/" + sys.argv[2] not in offer or "SOURCE_COMMIT" in offer:
        sys.exit("APK source offer does not identify the release commit")
    for path in apk.namelist():
        if re.search(r"(?:^|/)(?:libvips[^/]*|sharp[^/]*\.node)$", path, re.I):
            sys.exit("Review native dependency before redistribution: " + path)
