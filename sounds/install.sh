#!/bin/bash
# Copy only the rendered Pyxis theme. Never search the host for fallback assets.
set -euo pipefail
src="$(cd "$(dirname "$0")" && pwd)"
dest="${1:?theme directory required}"
install -d -m 0755 "$dest/stereo"
install -m 0644 "$src"/pyxis/*.wav "$src/index.theme" "$dest/"
# Echo takes flat stems. Give desktop clients the same audio under the
# standard event IDs without copying the samples or exposing a second set
# of names that bypass Echo's volume policy.
while read -r event cue; do
    test -s "$dest/$cue.wav" || { echo "Missing Pyxis cue $cue" >&2; exit 1; }
    ln -sfn "../$cue.wav" "$dest/stereo/$event.wav"
done < "$src/events"
