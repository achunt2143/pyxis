/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// How the desktop looks, for Vela's window and its start page: the theme and
// wallpaper settings, the clock's offset and the place the sun is asked about.
// Read from Echo with the calls any app may make, and kept current by its
// signals, so a change in Settings reaches an open window at once.

import { isDark } from "resource:///modules/PyxisSun.sys.mjs";

const lazy = {};

ChromeUtils.defineESModuleGetters(lazy, {
  PyxisEcho: "resource://gre/actors/PyxisBridgeParent.sys.mjs",
  setInterval: "resource://gre/modules/Timer.sys.mjs",
});

const CHANGED = "pyxis-look-changed";
// The last look, so the next start's first paint is already right.
const LAST_PREF = "pyxis.look.last";

const SETTINGS = {
  "pyxis.theme": "theme",
  "pyxis.wallpaper": "wallpaper",
  "pyxis.wallpaper.motion": "motion",
  "pyxis.wallpaper.pinnedTime": "pinnedTime",
  "pyxis.animations": "animations",
};

let look = {
  theme: "light",
  wallpaper: "daylight",
  motion: "flow",
  pinnedTime: null,
  animations: "full",
  utcOffsetMinutes: -new Date().getTimezoneOffset(),
  location: null,
};
let dark = null;
let started = false;

function apply(changes) {
  const next = { ...look, ...changes };
  const text = JSON.stringify(next);
  const nextDark = isDark(next, Date.now());
  if (text == JSON.stringify(look) && nextDark == dark) {
    return;
  }
  look = next;
  dark = nextDark;
  Services.prefs.setStringPref(LAST_PREF, text);
  share();
  Services.obs.notifyObservers(null, CHANGED);
}

// In every content process's memory before a page starts, so the start page
// has it for its first frame without asking or touching the disk.
function share() {
  Services.ppmm.sharedData.set(CHANGED, {
    ...look,
    theme: dark ? "dark" : "light",
  });
  Services.ppmm.sharedData.flush();
}

async function refresh() {
  const { PyxisEcho } = lazy;
  const read = (service, method, body, take) =>
    PyxisEcho.call(service, method, body).then(take, () => ({}));
  const parts = await Promise.all([
    ...Object.entries(SETTINGS).map(([key, name]) =>
      read("settings", "get", { key }, r =>
        r && "value" in r ? { [name]: r.value } : {}
      )
    ),
    read("time", "getClock", {}, r =>
      Number.isFinite(r?.utc_offset_minutes)
        ? { utcOffsetMinutes: r.utc_offset_minutes }
        : {}
    ),
    read("time", "getLocation", {}, r => ({
      location:
        Number.isFinite(r?.lat) && Number.isFinite(r?.lon)
          ? { lat: r.lat, lon: r.lon }
          : null,
    })),
  ]);
  apply(Object.assign({}, ...parts));
}

function onSignal(service, name, body) {
  if (service == "time" && name == "TimezoneChanged") {
    void refresh();
  } else if (service == "settings" && name == "SettingChanged") {
    if (Object.hasOwn(SETTINGS, body?.key)) {
      apply({ [SETTINGS[body.key]]: body.value });
    } else if (body?.key == "pyxis.location") {
      void refresh();
    }
  }
}

function start() {
  if (started) {
    return;
  }
  started = true;
  try {
    const last = JSON.parse(Services.prefs.getStringPref(LAST_PREF, "null"));
    look = { ...look, ...last };
  } catch (e) {
    // An unreadable note of the last look: start from the defaults.
  }
  dark = isDark(look, Date.now());
  share();
  lazy.PyxisEcho.listen(onSignal);
  void refresh();
  // Auto turns with the sun; asking again also reconnects if Echo restarted.
  lazy.setInterval(refresh, 60_000);
}

export const PyxisLook = {
  /** The observer topic told of every change. */
  CHANGED,

  get dark() {
    start();
    return dark;
  },

  /** What the start page draws from: `theme` is what it comes to, light or dark. */
  get current() {
    start();
    return { ...look, theme: dark ? "dark" : "light" };
  },
};
