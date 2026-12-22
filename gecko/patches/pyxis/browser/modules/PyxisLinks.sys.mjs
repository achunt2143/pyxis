/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// Links other apps open while Vela runs. Nova keeps them and says, without
// naming them, that some are waiting; Vela, the only app that may, takes them.
//
// Firefox's own way is a second process that hands the address over the D-Bus
// session bus. Apps have no such bus here, so it ended in "Close Firefox".

const lazy = {};

ChromeUtils.defineESModuleGetters(lazy, {
  BrowserWindowTracker: "resource:///modules/BrowserWindowTracker.sys.mjs",
  PyxisEcho: "resource://gre/actors/PyxisBridgeParent.sys.mjs",
});

let listening = false;

function open(url) {
  const uri = URL.parse(url)?.URI;
  if (!uri?.schemeIs("http") && !uri?.schemeIs("https")) {
    return;
  }
  // Never a private window: the page would be missing from its history.
  const win = lazy.BrowserWindowTracker.getTopWindow({ private: false });
  if (win) {
    win.openLinkIn(uri.spec, "tab", {
      fromExternal: true,
      inBackground: false,
      triggeringPrincipal: Services.scriptSecurityManager.createNullPrincipal(
        {}
      ),
    });
  } else {
    lazy.BrowserWindowTracker.openWindow({
      args: Object.assign(
        Cc["@mozilla.org/supports-string;1"].createInstance(
          Ci.nsISupportsString
        ),
        { data: uri.spec }
      ),
    });
  }
}

async function take() {
  try {
    const { urls } = await lazy.PyxisEcho.call("nova", "TakeBrowserUrls", {});
    urls.forEach(open);
  } catch (e) {
    console.error("PyxisLinks:", e);
  }
}

export const PyxisLinks = {
  /** From each window's delayed startup. Some may have come as Vela started. */
  start() {
    if (!listening) {
      listening = true;
      lazy.PyxisEcho.listen((service, name) => {
        if (service == "nova" && name == "BrowserUrlsWaiting") {
          void take();
        }
      });
      void take();
    }
  },
};
