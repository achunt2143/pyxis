"""Render the Alpha 8 cue set from Andrew's read-only Pyxis masters.

Run with Python 3, numpy, scipy and soundfile. The OS build consumes the
checked-in renders, so none of these dependencies are needed on the device.
"""
import argparse
from fractions import Fraction
from hashlib import sha256
from pathlib import Path

import numpy as np
from scipy.signal import resample_poly
import soundfile as sf

HERE = Path(__file__).resolve().parent
RATE = 44100
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('masters', type=Path)
parser.add_argument('--out', type=Path, default=HERE / 'pyxis')
args = parser.parse_args()
masters, out = args.masters.resolve(), args.out.resolve()
if out == masters or masters in out.parents:
    parser.error('Choose an output outside the masters directory')
for line in (HERE / 'originals.sha256').read_text().splitlines():
    digest, filename = line.split()
    if sha256((masters / filename).read_bytes()).hexdigest() != digest:
        parser.error(f'Unexpected source version for {filename}')
out.mkdir(parents=True, exist_ok=True)


def source(name):
    return masters / f'pyxis_{name}.wav'


def read(name):
    data, rate = sf.read(source(name), always_2d=True)
    assert rate == RATE and data.shape[1] == 2
    return data


def frames(seconds):
    return round(seconds * RATE)


def fade(x, length=.012):
    x = x.copy()
    n = min(len(x), frames(length))
    x[-n:] *= np.cos(np.linspace(0, np.pi / 2, n))[:, None] ** 2
    return x


def emit(name, x, peak):
    # Cap the reconstructed waveform as well as the sample peaks.
    x = fade(x)
    top = np.max(np.abs(resample_poly(x, 4, 1, axis=0)))
    x *= 10 ** (peak / 20) / top
    path = out / (name + '.wav')
    if path.is_symlink() or (path.exists() and path.stat().st_nlink > 1):
        raise ValueError(f'Refusing to replace a linked file: {path}')
    sf.write(path, x, RATE, subtype='PCM_16')


def transpose(x, semitones):
    ratio = Fraction(2 ** (-semitones / 12)).limit_denominator(512)
    return resample_poly(x, ratio.numerator, ratio.denominator, axis=0)


def layer(duration, *parts):
    result = np.zeros((frames(duration), 2))
    for when, gain, x in parts:
        dst = result[frames(when):frames(when) + len(x)]
        dst += gain * x[:len(dst)]
    return result


def glass(midi, decay):
    # Short pitched resonance with a rapidly disappearing inharmonic partial.
    t = np.arange(frames(decay * 7))[:, None] / RATE
    phase = 2 * np.pi * 440 * 2 ** ((midi - 69) / 12) * t
    envelope = (1 - np.exp(-t / .003)) * np.exp(-t / decay)
    return envelope * (np.sin(phase) + .09 * np.sin(2.74 * phase) * np.exp(-t / .015))


# Keep the signature, the two syllables of Error, and the long-form pieces
# sample-for-sample. Promo is a film score and stays outside the OS image.
for original, name in [('flow', 'boot'), ('error', 'error'), ('spark', 'spark'),
                       ('core-mnemonic', 'core-mnemonic'), ('horizon-alarm', 'horizon-alarm')]:
    target = out / (name + '.wav')
    if target.is_symlink() or (target.exists() and target.stat().st_nlink > 1):
        raise ValueError(target)
    target.write_bytes(source(original).read_bytes())

# The first three unaccompanied strikes are the actual D, G and A of Core Mnemonic.
motif = read('core-mnemonic')
d, g, a = (fade(motif[frames(t):frames(t + .175)], .025) for t in [0, .2, .4])
emit('notification', fade(read('notification')[:frames(1.15)], .085), -6.8)
emit('im-text', read('im-text'), -7.3)
emit('email', layer(.36, (0, 1, read('email')), (.09, .042, glass(76, .046))), -7)
emit('task', layer(.44, (0, .8, transpose(d, 12)), (.069, .86, transpose(g, 12)),
                   (.152, .91, transpose(a, 12)), (.154, .10, glass(81, .051))), -8)
emit('success', layer(.43, (0, 1, transpose(read('success'), 2)),
                      (.106, .115, glass(81, .056))), -5)
emit('timer', read('timer'), -7.5)

# Retain the reciprocal pair and its rhythm. E-flat/A-flat becomes D/G.
for event in ['hw-connected', 'hw-disconnected']:
    emit(event, transpose(read(event), -1), -7)
emit('hw-safe-remove', layer(.57, (0, 1, read('hw-safe-remove')),
                             (.193, .16, glass(62, .061))), -6)
emit('hw-error', layer(.45, (0, 1, read('hw-error')), (.01, .10, g), (.136, .13, d)), -6.5)
emit('battery-charging', layer(.39, (0, 1, g), (.103, .94, a),
                              (.101, .08, glass(69, .05))), -6.5)
emit('battery-done', transpose(read('battery-done'), 2), -7)
emit('battery-not-charging', read('battery-not-charging'), -7)
emit('low-battery', read('battery-low'), -3.2)
emit('very-low-battery', read('battery-very-low'), -3)
emit('warning', layer(.36, (0, .7, g), (.093, .38, d)), -8)

# A farewell in the same room as the reference chord. Leave a short quiet tail
# before PipeWire stops. Sign out stays lighter and ends sooner.
emit('sign-out', fade(read('sign-out')[:frames(.92)], .1), -7)
emit('shutdown', fade(layer(1.48, (0, .45, glass(76, .066)), (.12, .85, a),
                           (.235, .75, g), (.36, .86, d),
                           (.364, .235, glass(50, .215)), (.366, .18, glass(57, .18)),
                           (.37, .12, glass(64, .16)), (.36, .39, read('shutdown'))), .28), -5.5)
emit('screen-lock', layer(.21, (0, .82, read('screen-lock')), (.01, .095, glass(62, .026))), -8)
emit('screen-unlock', layer(.29, (0, 1, read('screen-unlock')), (.055, .08, glass(81, .043))), -7)
emit('click', read('click'), -9)
emit('swipe', read('swipe'), -19)
emit('screen-capture', layer(.24, (0, .7, read('click')), (.031, .55, read('swipe')),
                            (.045, .15, glass(79, .022))), -9)

# Optional window gestures. Keep the pitch bends, soften the upper octave,
# and let close fall into the D of the opening motif.
for event in ['window-maximize', 'window-unmaximize']:
    emit(event, transpose(read(event), -5), -15)
for event in ['window-minimize', 'window-restore']:
    emit(event, read(event), -12)
emit('window-close', layer(.26, (0, .45, read('window-close')), (0, .26, read('swipe')),
                           (.014, .14, glass(62, .034))), -13)
