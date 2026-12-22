#!/usr/bin/env python3
"""How loud each sound is, and how close to clipping.

    python3 sounds/loudness.py [DIR]

ITU-R BS.1770-4: K-weighting, then the loudest 400 ms ("momentary"), because
most cues are shorter than integrated loudness needs to mean anything; a cue
shorter than 400 ms is measured in a 400 ms window, as the ear does. True peak
is the 4x oversampled peak. Needs only numpy.
"""
import sys
import wave
from pathlib import Path

import numpy as np


def read(path):
    with wave.open(str(path)) as w:
        assert w.getsampwidth() == 2, path
        data = np.frombuffer(w.readframes(w.getnframes()), "<i2").reshape(-1, w.getnchannels())
        return data / 32768.0, w.getframerate()


def k_response(freqs, rate):
    """|H| of the two K-weighting stages, for any rate (the analogue prototypes)."""
    def biquad(b, a):
        z = np.exp(-2j * np.pi * freqs / rate)
        return (b[0] + b[1] * z + b[2] * z * z) / (a[0] + a[1] * z + a[2] * z * z)

    f, g, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = np.tan(np.pi * f / rate)
    vh, vb = 10 ** (g / 20), (10 ** (g / 20)) ** 0.4996667741545416
    n = 1 + k / q + k * k
    shelf = biquad([(vh + vb * k / q + k * k) / n, 2 * (k * k - vh) / n, (vh - vb * k / q + k * k) / n],
                   [1, 2 * (k * k - 1) / n, (1 - k / q + k * k) / n])
    f, q = 38.13547087602444, 0.5003270373238773
    k = np.tan(np.pi * f / rate)
    n = 1 + k / q + k * k
    high = biquad([1, -2, 1], [1, 2 * (k * k - 1) / n, (1 - k / q + k * k) / n])
    return shelf * high


def momentary(data, rate):
    """Loudest 400 ms, LUFS."""
    win = int(0.4 * rate)
    pad = np.zeros((win, data.shape[1]))
    x = np.concatenate([pad, data, pad])
    n = 1 << int(np.ceil(np.log2(len(x) + rate)))
    spec = np.fft.rfft(x, n, axis=0) * k_response(np.fft.rfftfreq(n, 1 / rate), rate)[:, None]
    y = np.fft.irfft(spec, n, axis=0)[: len(x)]
    power = np.concatenate([[0], np.cumsum((y ** 2).sum(axis=1))])
    return -0.691 + 10 * np.log10(max((power[win:] - power[:-win]).max() / win, 1e-12))


def true_peak(data):
    """dBTP."""
    n = len(data)
    spec = np.fft.rfft(data, axis=0)
    up = np.fft.irfft(spec, n * 4, axis=0) * 4
    return 20 * np.log10(max(np.abs(up).max(), np.abs(data).max(), 1e-9))


def main():
    where = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent / "pyxis"
    for path in sorted(where.glob("*.wav")):
        data, rate = read(path)
        print(f"{path.stem:22} {momentary(data, rate):7.1f} LUFS {true_peak(data):6.1f} dBTP {len(data) / rate:6.2f} s")


if __name__ == "__main__":
    main()
