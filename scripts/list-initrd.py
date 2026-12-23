#!/usr/bin/env python3
"""Print every path in an initrd: several cpio archives, one after another,
each perhaps zstd-compressed, with padding between. `cpio -t` stops at the end
of the first."""
import subprocess
import sys


def frame_end(data, at):
    """Where the zstd frame at `at` ends (RFC 8878, 3.1.1): zstd itself stops
    with an error at the padding between two of them."""
    flags = data[at + 4]
    single = flags >> 5 & 1
    content_size = (single, 2, 4, 8)[flags >> 6]
    at += 5 + (not single) + (0, 1, 2, 4)[flags & 3] + content_size
    last = 0
    while not last:
        block = int.from_bytes(data[at:at + 3], "little")
        last, kind, size = block & 1, block >> 1 & 3, block >> 3
        at += 3 + (1 if kind == 1 else size)
    return at + 4 * (flags >> 2 & 1)


def names(data):
    at = 0
    while at < len(data):
        if data[at] == 0:  # padding between archives
            at += 1
        elif data[at:at + 4] == b"\x28\xb5\x2f\xfd":
            end = frame_end(data, at)
            yield from names(subprocess.run(["zstd", "-dcq"], input=data[at:end],
                                            capture_output=True, check=True).stdout)
            at = end
        elif data[at:at + 6] in (b"070701", b"070702"):
            field = [int(data[at + 6 + 8 * i:at + 14 + 8 * i], 16) for i in range(13)]
            size, length = field[6], field[11]
            name = data[at + 110:at + 110 + length - 1].decode()
            if name != "TRAILER!!!":
                yield name
            at = (at + 110 + length + 3) & ~3
            at = (at + size + 3) & ~3
        else:
            sys.exit(f"list-initrd: neither cpio nor zstd at byte {at}")


if __name__ == "__main__":
    with open(sys.argv[1], "rb") as f:
        print("\n".join(names(f.read())))
