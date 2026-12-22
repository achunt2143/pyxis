/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// Whether Pyxis is dark: `pyxis.theme`, with "auto" asked of the sun. Plain
// arithmetic with no Gecko in it, so pyxis-experience's start.test.ts can run
// this very file against the shell's own rule (app-sdk's resolveTheme in
// usePyxisTheme.ts, sun.ts and daylight.ts) and fail when they part.

const RAD = Math.PI / 180;
const DAY_MS = 86_400_000;

// Dark from civil dusk to civil dawn.
const DARK_BELOW_DEG = -6;

// With no place to ask about: sunrise 06:30, sunset 18:30, 50 degrees at noon.
function fixedDayElevation(nowMs, utcOffsetMinutes) {
  const minutes = nowMs / 60_000 + utcOffsetMinutes;
  return 50 * Math.cos(((minutes - 750) / 720) * Math.PI);
}

// NOAA's solar position. Refraction is a few hundredths of a degree at six
// below the horizon, and is the last term here.
function elevationAt(nowMs, { lat, lon }) {
  const t = (nowMs / DAY_MS + 2440587.5 - 2451545) / 36525;
  const l0 = 280.46646 + t * (36000.76983 + t * 0.0003032);
  const m = (357.52911 + t * (35999.05029 - 0.0001537 * t)) * RAD;
  const e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
  const c =
    Math.sin(m) * (1.914602 - t * (0.004817 + 0.000014 * t)) +
    Math.sin(2 * m) * (0.019993 - 0.000101 * t) +
    Math.sin(3 * m) * 0.000289;
  const omega = (125.04 - 1934.136 * t) * RAD;
  const long = (l0 + c - 0.00569 - 0.00478 * Math.sin(omega)) * RAD;
  const obliq =
    (23 +
      (26 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60) / 60 +
      0.00256 * Math.cos(omega)) *
    RAD;
  const decl = Math.asin(Math.sin(obliq) * Math.sin(long));
  const y = Math.tan(obliq / 2) ** 2;
  const l = 2 * l0 * RAD;
  const eqTime =
    (4 / RAD) *
    (y * Math.sin(l) -
      2 * e * Math.sin(m) +
      4 * e * y * Math.sin(m) * Math.cos(l) -
      0.5 * y * y * Math.sin(2 * l) -
      1.25 * e * e * Math.sin(2 * m));
  const hour = ((nowMs / 60_000 + eqTime + 4 * lon) / 4 - 180) * RAD;
  const sine =
    Math.sin(lat * RAD) * Math.sin(decl) +
    Math.cos(lat * RAD) * Math.cos(decl) * Math.cos(hour);
  const elevation = Math.asin(Math.max(-1, Math.min(1, sine))) / RAD;
  return elevation < -0.575
    ? elevation - 20.772 / Math.tan(elevation * RAD) / 3600
    : elevation;
}

/** `look`: {theme, utcOffsetMinutes, location: {lat, lon} | null}. */
export function isDark(look, nowMs) {
  if (look.theme != "auto") {
    return look.theme == "dark";
  }
  const elevation = look.location
    ? elevationAt(nowMs, look.location)
    : fixedDayElevation(nowMs, look.utcOffsetMinutes);
  return elevation < DARK_BELOW_DEG;
}
