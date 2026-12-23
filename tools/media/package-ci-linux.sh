#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build --tag paida-ubuntu-clean --file tools/media/Dockerfile.clean tools/media
mkdir -p evidence
docker run --rm --network none --shm-size 1g \
  -v "$PWD/dist:/packages:ro" -v "$PWD/tools:/test/tools:ro" -v "$PWD/samples:/test/samples:ro" \
  -v "$PWD/tests/fixtures/studio11:/test/tests/fixtures/studio11:ro" \
  -v "$PWD/evidence:/evidence" paida-ubuntu-clean bash -euc '
    chown tester /evidence
    dpkg -i /packages/*.deb
    cd /test
    runuser -u tester -- bash tools/media/test-linux.sh /usr/bin/paida-preview /evidence
    dpkg --purge paida-preview
    test ! -e /usr/bin/paida-preview
    runuser -u tester -- bash -euc "mkdir /home/tester/portable; tar -xzf /packages/*.tar.gz -C /home/tester/portable; python3 tools/media/verify.py /home/tester/portable/Paida /evidence/linux-portable.json"
  '
