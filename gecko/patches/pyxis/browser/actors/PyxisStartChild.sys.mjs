/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// Gives Vela's start page, and nothing else, `window.pyxisStart`: the open
// tabs, bookmarks and history it shows, the few changes it can make, and how
// the desktop looks, so the page can match it.
// PyxisStartParent checks which page is asking and does the work; see its
// header. The page's half is pyxis-experience,
// packages/apps/browser/src/start/.

const CALLS = [
  "getLook",
  "getState",
  "switchToTab",
  "addBookmark",
  "removeBookmark",
  "removeFromHistory",
  "clearHistory",
];

export class PyxisStartChild extends JSWindowActorChild {
  #onChange = null;

  actorCreated() {
    const window = this.contentWindow;
    if (!window) {
      return;
    }
    const api = Cu.createObjectIn(window);
    for (const name of CALLS) {
      Cu.exportFunction(arg => this.#call(window, name, arg), api, {
        defineAs: name,
      });
    }
    Cu.exportFunction(
      callback => {
        this.#onChange = typeof callback == "function" ? callback : null;
      },
      api,
      { defineAs: "onChange" }
    );
    // Shared by PyxisLook.sys.mjs. A private window is always dark.
    const look = Services.cpmm.sharedData.get("pyxis-look-changed");
    if (look) {
      if (this.browsingContext.usePrivateBrowsing) {
        look.theme = "dark";
      }
      api.look = Cu.cloneInto(look, window);
    }
    window.wrappedJSObject.pyxisStart = api;
  }

  // The event that brings the actor to life before the page's own script.
  handleEvent() {}

  receiveMessage(message) {
    if (message.name == "PyxisStart:Changed") {
      try {
        this.#onChange?.();
      } catch (e) {
        console.error(e);
      }
    }
  }

  #call(window, name, arg) {
    return new window.Promise((resolve, reject) => {
      // Plain data only: what the page passes is copied as JSON.
      let data = null;
      try {
        data = arg === undefined ? null : JSON.parse(JSON.stringify(arg));
      } catch (e) {
        reject(new window.Error("bad argument"));
        return;
      }
      this.sendQuery(`PyxisStart:${name}`, data).then(
        result => resolve(Cu.cloneInto(result, window)),
        e => reject(new window.Error(e?.message ?? String(e)))
      );
    });
  }
}
