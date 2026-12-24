#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build --tag paida-ubuntu-clean --file tools/media/Dockerfile.clean tools/media
mkdir -p evidence
docker run --rm --network none --shm-size 1g \
  -v "$PWD/dist:/packages:ro" -v "$PWD/tools:/test/tools:ro" -v "$PWD/samples:/test/samples:ro" \
  -v "$PWD/tests/fixtures/studio11:/test/tests/fixtures/studio11:ro" \
  -v "$PWD/crates/paida-runtime/src/director_step:/test/crates/paida-runtime/src/director_step:ro" \
  -v "$PWD/evidence:/evidence" paida-ubuntu-clean bash -euc '
    chown tester /evidence
    dpkg -i /packages/*.deb
    cd /test
    runuser -u tester -- python3 tools/media/check-notices.py --platform linux --root /usr/lib/paida-preview --source-root /test --deb-system --evidence /evidence/notices-linux.json
    runuser -u tester -- bash tools/media/test-linux.sh /usr/bin/paida-preview /evidence
    dpkg --purge paida-preview
    for gone in /usr/bin/paida-preview /usr/bin/paida-preview-cpu /usr/lib/paida-preview/notices /usr/lib/paida-preview/Rune-LICENSE.txt /usr/share/doc/paida-preview/copyright /usr/share/applications/paida-preview.desktop /usr/share/icons/hicolor/scalable/apps/paida-preview.svg; do
      test ! -e "$gone" && test ! -L "$gone"
    done
    runuser -u tester -- bash -euc "mkdir /home/tester/portable; tar -xzf /packages/*.tar.gz -C /home/tester/portable; python3 tools/media/check-notices.py --platform linux --root /home/tester/portable --source-root /test --evidence /evidence/notices-linux-portable.json; python3 tools/media/verify.py /home/tester/portable/Paida /evidence/linux-portable.json"
  '
