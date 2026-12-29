# Kernel patches

`scripts/build-kernel.sh` applies `<arch>-*.patch` to the kernel it builds. The
first four `arm64-000*` files are for the Samsung Galaxy Book2 (SM-W737), and are
written to be sent to Linux as they are; so are 0006, 0008, 0009, 0012, 0013, 0021 to 0025 and 0015 to
0019. 0010 and 0011 come from there. 0005, 0007, 0014 and 0020 are Pyxis's own and stay here.

| Patch | What it is |
|---|---|
| 0001 | Device tree binding for the Renesas ISL9238 charger |
| 0002 | The charger's driver, `drivers/power/supply/isl9238-charger.c`. Charges the tablet (2026-12-28). Since 2026-12-29 it keeps to what the USB-C ports say the adapter can give |
| 0003 | The tablet's battery and charger |
| 0004 | The tablet's touchscreen (stands on its own) |
| 0005 | `ufs_qcom.power_saving=0`, a switch for the storage driver's power saving. Not for Linux: it hides a fault whose cause isn't known |
| 0006 | The chip between the graphics chip and the screen (SN65DSI86): use one channel even if the firmware used two. Works on the tablet (2026-12-28): 2160x1440 |
| 0007 | A second description of the tablet, with the graphics chip and the screen on. Works on the tablet (2026-12-28). A second one so that the start menu's basic entry can keep the firmware's picture; for Linux it belongs in the first. Since 2026-12-28 it has the reset line of the chip between them (pin 96): without it Linux set that chip up anew while the firmware's picture was running, and two starts of five were dark |
| 0008 | The speakers' amplifier (WSA8810) obeys a limit that the machine's driver sets. It ignored one |
| 0009 | Limits for this tablet: speakers +15 dB in the amplifier (needs 0022) and 0 dB before it; headphones 0 dB. Without them "100 %" means +40 dB, for the headphones too. Until 2026-12-28 the speakers had 6 dB less and were heard as "a bit quiet" |
| 0010 | From Linux itself (commit 34430741db6b): the sound chip's clock stays on, or settings written while it is off are lost without a word |
| 0011 | From Linux itself (commit 6ccec91c3535): no free port to the speakers is an error, not silence |
| 0012 | What switches an amplifier on is written a second time, just before its output: the link to them drops commands as a sound begins. With it both amplifiers hold every setting on the tablet (2026-12-28, second trial) |
| 0013 | A sound that is set up a second time gives its channels to the speakers back first. From reading the driver, not seen happening |
| 0014 | Not for Linux: lets the logs on the stick show what the amplifiers really hold. Its first version also asked the codec, which left that on the wrong page of its registers and broke the link to the amplifiers |
| 0015 | One register access to the speakers' link at a time. Two could mix, and a command for an amplifier ended up as the layout of the sound's channels: seen in the second trial's log |
| 0016 | The sound processor's driver no longer offers 24-bit sound, which it hands over 256 times too quiet and distorted. PipeWire chose it. A known fault of every SDM845 device; postmarketOS has a setting against it. Heard on the tablet: not yet |
| 0017 | After the screen is switched on, the panel itself is asked whether it has a picture, and the link is set up again if not. Linux only asked the chip before the panel, which was content in the dark starts too. Not seen on the tablet yet |
| 0018 | The tablet's panel by its number, with the timings most panels have. Not seen on the tablet yet |
| 0019 | The maker's logo is kept on a machine that starts with a device tree: the picture is found through an ACPI table that Linux skips then. Works in the emulator, with its firmware's logo (2026-12-28) |
| 0020 | Not for Linux: the log has what the panel says about itself. Reads only |
| 0021 | Brightness. The panel accepts the eDP standard's brightness registers and does nothing with them; this uses its controller's own, as Windows does. Measured on the tablet by hand (1008 mA at full, 343 mA at 6 %, white picture), the driver itself not yet |
| 0022 | The speaker amplifiers keep the volume they were given: the driver set 12 dB again at every start of a sound. On the tablet: not yet |
| 0023 | The volume buttons, from the ACPI tables. Works on the tablet (0.8.0-alpha8.2) |
| 0024 | The USB-C ports' chip (Samsung S2MM005), its power side: lets a charger's power in whenever it is plugged in, asks for 20 V, and tells the charger how much it may draw. Tried on the tablet with modules loaded by hand (2026-12-29): made to start over, it is back at 20 V after 0.9 s and charging after 1.6 s. With 0.8.0-alpha8.4 both ports took a real charger, plugged in while it ran (20 V, 1250 mA) |
| 0025 | The tablet's two USB-C ports. Their interrupts both arrive (2026-12-29) |

The link to the amplifiers is also kept awake, by a udev rule
(`mkosi/w737/tree/usr/lib/udev/rules.d/60-pyxis-w737-sound.rules`).

`isl9238-test/run.sh` tests the charger's and the USB-C ports' drivers against pretend chips.

A kernel tree in `target/` keeps a list of the patches it has (`.pyxis-patches`). After changing a patch, change
the tree too and write the patch's new `sha256sum` there, or move the tree away and have it made anew.

## Before sending 0001 to 0003

1. **A charge on the real tablet: done** (2026-12-28). 1224 mA set, 1199 mA into the battery, so the sense
   resistor is the usual 10 mOhm; no break in 25 minutes. It ends when the battery asks for nothing (86 %,
   seen 2026-12-29).
2. Read all of it and be ready to answer for it. Then put your name and address
   in place of `YOUR NAME <YOUR@EMAIL>` (each patch's `From:` and 0001's
   `maintainers`), and add your own `Signed-off-by:`. An AI may not add that
   line (`Documentation/process/coding-assistants.rst`), which is why
   `checkpatch.pl` says it is missing.
3. Put them on the newest tree and build again: `linux-power-supply.git`, branch
   `for-next`, for 0001 and 0002, `linux-next` for 0003 and 0004.
4. `make dt_binding_check DT_SCHEMA_FILES=renesas,isl9238.yaml` and
   `make CHECK_DTBS=y qcom/sdm850-samsung-w737.dtb`. Not run yet: they need
   `pip install dtschema`.
5. Search https://lore.kernel.org/linux-pm/ for "isl9238" and "isl923x" by hand:
   it refuses programs. Mainline had no such driver on 2026-12-27.

## Before sending 0024 and 0025

What they work with was worked out from Samsung's Windows driver, the ACPI tables and the firmware's log, not from
a datasheet: say so. Reviewers will likely want three things that aren't there: a binding document for
`samsung,s2mm005`; the limits (20 V, 25 W, 2 A) from the connector's `sink-pdos` rather than in the driver; and a
Type-C port (`drivers/usb/typec`), so that data and display roles have a place later. The name `s2mm005` is in
Samsung's Android kernels too, whose driver can be compared with this one.

## Sending

`git format-patch --cover-letter -v1`, then `git send-email` to whoever
`scripts/get_maintainer.pl` names: Sebastian Reichel and linux-pm for 0001 and
0002, the device tree maintainers and list for 0001, 0003 and 0004, and Bjorn
Andersson, Konrad Dybcio and linux-arm-msm for 0003 and 0004.

The cover letter has to say how the patches were made. A draft of that part:

> The driver, its binding and the device tree changes were written by an AI
> assistant (Claude) at my request, from the public datasheet, register reads on
> the tablet and its ACPI tables. I have reviewed them. They were tested with a
> simulated charger and the real sbs-battery driver under KUnit on UML, with
> KASAN and lockdep, and on the tablet: [what happened].
