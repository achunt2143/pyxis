# The long run

Opens and closes everything for as long as you like and prints what was left
behind. Nothing here asserts: read the numbers. First used 2026-12-27; what it
found is in `docs/internal/pyxis-robustness-plan.md`.

    scripts/serial-tests/soak/run.sh soak 22          # about 40 minutes
    scripts/serial-tests/soak/run.sh soak 22 stick    # at a USB stick's speed
    scripts/serial-tests/soak/run.sh break            # full disk, no memory, kills
    scripts/serial-tests/soak/run.sh why              # which action costs memory
    scripts/serial-tests/soak/run.sh lock             # crashes while locked

- `closedN` lines are taken after every app has closed. A figure that climbs
  with N is a leak: `echofd` and `shellproc` by one a round is what the
  Terminal leak looks like.
- The harness writes its output at the end, so `target/soak/*.out` stays empty
  while it runs.
- A dev image logs at `debug`: its log sizes say nothing about a release.
- The VM's frame rate is a guide only. It can't stand for a real GPU.
