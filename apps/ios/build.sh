#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
case "${1:-device}" in
    device) sdk=iphoneos ;;
    simulator) sdk=iphonesimulator ;;
    *) echo "Usage: $0 [device|simulator]" >&2; exit 2 ;;
esac
# A target build needs only the SDK, even on Macs without a simulator runtime.
xcodebuild -project apps/ios/Notum.xcodeproj -target Notum -configuration Release \
    -sdk "$sdk" SYMROOT="$PWD/build/ios/Build/Products" OBJROOT="$PWD/build/ios/Build/Intermediates" \
    MARKETING_VERSION="${MARKETING_VERSION:-0.1.10}" CODE_SIGNING_ALLOWED=NO build
