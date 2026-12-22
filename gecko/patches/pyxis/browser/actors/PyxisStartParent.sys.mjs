/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// What Vela's start page shows: the window's open tabs, the bookmarks and the
// history, read from this browser and handed to that one page.
//
// It stays inside the browser on purpose. Nothing goes over Echo, so no other
// app, the shell included, can ask what tabs or pages a person has open, and
// no permission has to exist for it. DesktopActorRegistry registers the actor
// only in a profile whose `pyxis.newtab.url` is set (Nova writes it for the
// browser), for that exact address, top level only; every message is checked
// against the same pref here, so a page that isn't the start page gets
// nothing even if it reaches the actor. In a private window it gets only how
// the desktop looks (its wallpaper and theme), which says nothing about pages.

const lazy = {};

ChromeUtils.defineESModuleGetters(lazy, {
  PlacesUIUtils: "moz-src:///browser/components/places/PlacesUIUtils.sys.mjs",
  PlacesUtils: "resource://gre/modules/PlacesUtils.sys.mjs",
  PyxisLook: "resource:///modules/PyxisLook.sys.mjs",
  PrivateBrowsingUtils: "resource://gre/modules/PrivateBrowsingUtils.sys.mjs",
  clearTimeout: "resource://gre/modules/Timer.sys.mjs",
  setTimeout: "resource://gre/modules/Timer.sys.mjs",
});

// One message for a burst of tab and history changes, not one each.
const CHANGE_DELAY_MS = 150;
const MAX_BOOKMARKS = 500;
const MAX_HISTORY = 100;
// A favicon bigger than this is left out; the page draws an initial.
const MAX_ICON_CHARS = 64 * 1024;

const TAB_EVENTS = [
  "TabOpen",
  "TabClose",
  "TabMove",
  "TabSelect",
  "TabAttrModified",
];
const PLACES_EVENTS = [
  "page-visited",
  "page-title-changed",
  "page-removed",
  "history-cleared",
  "bookmark-added",
  "bookmark-removed",
  "bookmark-title-changed",
  "bookmark-url-changed",
];

// History's rows: pages people went to, newest first. Never file: pages (this
// one is visited with every new tab) or redirect hops (`hidden`).
const HISTORY_WHERE = `last_visit_date NOT NULL AND hidden = 0
  AND (url_hash BETWEEN hash('http', 'prefix_lo') AND hash('http', 'prefix_hi')
    OR url_hash BETWEEN hash('https', 'prefix_lo') AND hash('https', 'prefix_hi'))`;

function isWeb(url) {
  return url?.startsWith("http://") || url?.startsWith("https://");
}

function webURL(text) {
  const url = typeof text == "string" ? URL.parse(text) : null;
  return url && isWeb(url.href) && url.hostname ? url : null;
}

export class PyxisStartParent extends JSWindowActorParent {
  #timer = null;
  #look = null;
  #watched = null;
  #onEvent = () => this.#changed();
  #windowListener = {
    onOpenWindow: () => this.#changed(),
    onCloseWindow: () => this.#changed(),
  };

  didDestroy() {
    if (this.#timer) {
      lazy.clearTimeout(this.#timer);
      this.#timer = null;
    }
    if (this.#look) {
      Services.obs.removeObserver(this.#look, lazy.PyxisLook.CHANGED);
      this.#look = null;
    }
    if (this.#watched) {
      for (const window of this.#watched) {
        for (const type of TAB_EVENTS) {
          window.gBrowser?.tabContainer.removeEventListener(
            type,
            this.#onEvent
          );
        }
      }
      this.#watched = null;
      Services.wm.removeListener(this.#windowListener);
      lazy.PlacesUtils.observers.removeListener(PLACES_EVENTS, this.#onEvent);
    }
  }

  async receiveMessage(message) {
    if (!this.#isStartPage()) {
      throw new Error("not Vela's start page");
    }
    if (message.name == "PyxisStart:getLook") {
      return this.#currentLook();
    }
    if (this.browsingContext.usePrivateBrowsing) {
      throw new Error("nothing about pages in a private window");
    }
    const { data } = message;
    switch (message.name) {
      case "PyxisStart:getState":
        this.#watch();
        return this.#state();
      case "PyxisStart:switchToTab":
        return this.#switchToTab(data);
      case "PyxisStart:addBookmark":
        return this.#addBookmark(data ?? {});
      case "PyxisStart:removeBookmark":
        return this.#removeBookmark(data);
      case "PyxisStart:removeFromHistory": {
        const url = webURL(data);
        return !!url && lazy.PlacesUtils.history.remove(url);
      }
      case "PyxisStart:clearHistory":
        await lazy.PlacesUtils.history.clear();
        return true;
    }
    throw new Error(`unknown message ${message.name}`);
  }

  #isStartPage() {
    const allowed = Services.prefs.getStringPref("pyxis.newtab.url", "");
    const context = this.browsingContext;
    return (
      !!allowed &&
      !!context &&
      !context.parent &&
      this.manager.documentURI?.specIgnoringRef == allowed
    );
  }

  #currentLook() {
    if (!this.#look) {
      this.#look = { observe: () => this.#changed() };
      Services.obs.addObserver(this.#look, lazy.PyxisLook.CHANGED);
    }
    const look = lazy.PyxisLook.current;
    // A private window is always dark.
    return this.browsingContext.usePrivateBrowsing
      ? { ...look, theme: "dark" }
      : look;
  }

  get #browser() {
    return this.browsingContext?.top.embedderElement ?? null;
  }

  // Every ordinary browser window, this page's own first.
  #windows() {
    const own = this.#browser?.documentGlobal;
    const windows = [...Services.wm.getEnumerator("navigator:browser")].filter(
      window =>
        !window.closed &&
        window.gBrowser?.tabContainer &&
        !lazy.PrivateBrowsingUtils.isWindowPrivate(window)
    );
    return windows.sort((a, b) => (b === own) - (a === own));
  }

  #watch() {
    if (!this.#watched) {
      this.#watched = new Set();
      Services.wm.addListener(this.#windowListener);
      lazy.PlacesUtils.observers.addListener(PLACES_EVENTS, this.#onEvent);
    }
    for (const window of this.#windows()) {
      if (!this.#watched.has(window)) {
        this.#watched.add(window);
        for (const type of TAB_EVENTS) {
          window.gBrowser.tabContainer.addEventListener(type, this.#onEvent);
        }
      }
    }
    for (const window of this.#watched) {
      if (window.closed) {
        this.#watched.delete(window);
      }
    }
  }

  #changed() {
    this.#timer ??= lazy.setTimeout(() => {
      this.#timer = null;
      try {
        this.sendAsyncMessage("PyxisStart:Changed");
      } catch (e) {
        // The page went away between the change and now.
      }
    }, CHANGE_DELAY_MS);
  }

  async #state() {
    const [tabs, bookmarks, history] = await Promise.all([
      this.#tabs(),
      this.#bookmarks(),
      this.#history(),
    ]);
    return { tabs, bookmarks, ...history };
  }

  // The open web pages. Start pages and Vela's own pages (settings, about:)
  // are left out, except a page that failed, whose address is still the web's.
  async #tabs() {
    const tabs = [];
    for (const window of this.#windows()) {
      for (const tab of window.gBrowser.tabs) {
        const browser = tab.linkedBrowser;
        const url = browser?.currentURI?.spec;
        if (tab.closing || browser === this.#browser || !isWeb(url)) {
          continue;
        }
        const shown = browser.documentURI?.spec ?? "";
        tabs.push({
          id: tabId(tab),
          url,
          title: tab.label || url,
          loading: tab.hasAttribute("busy"),
          failed: /^about:(neterror|certerror|httpsonlyerror)/.test(shown),
          playing: tab.soundPlaying && !tab.muted,
          icon: window.gBrowser.getIcon(tab) ?? "",
        });
      }
    }
    return Promise.all(
      tabs.map(async entry => ({
        ...entry,
        icon: await iconFor(entry),
      }))
    );
  }

  async #bookmarks() {
    const recent = await lazy.PlacesUtils.bookmarks.getRecent(MAX_BOOKMARKS);
    // Newest first, but ones added together (the set a new profile starts
    // with) in the order they are filed.
    recent.sort(
      (a, b) =>
        Math.floor(b.dateAdded / 1000) - Math.floor(a.dateAdded / 1000) ||
        a.index - b.index
    );
    const seen = new Set();
    const bookmarks = [];
    for (const { title, url } of recent) {
      if (isWeb(url.href) && !seen.has(url.href)) {
        seen.add(url.href);
        bookmarks.push({ title, url: url.href });
      }
    }
    return bookmarks;
  }

  async #history() {
    const db = await lazy.PlacesUtils.promiseDBConnection();
    const rows = await db.executeCached(
      `SELECT url, title, last_visit_date FROM moz_places
       WHERE ${HISTORY_WHERE} ORDER BY last_visit_date DESC LIMIT :limit`,
      { limit: MAX_HISTORY }
    );
    const count = await db.executeCached(
      `SELECT COUNT(*) AS n FROM moz_places WHERE ${HISTORY_WHERE}`
    );
    return {
      history: rows.map(row => ({
        url: row.getResultByName("url"),
        title: row.getResultByName("title") ?? "",
        // Places keeps microseconds.
        visitedAt: Math.floor(row.getResultByName("last_visit_date") / 1000),
      })),
      historyCount: count[0].getResultByName("n"),
    };
  }

  // Shows a tab that is already open. The start page's own tab closes behind
  // it when it has been nowhere else, as switching from the address bar does.
  #switchToTab(id) {
    for (const window of this.#windows()) {
      for (const tab of window.gBrowser.tabs) {
        if (tab.closing || tabId(tab) !== id) {
          continue;
        }
        const browser = this.#browser;
        const own = browser?.documentGlobal.gBrowser;
        const ownTab = own?.getTabForBrowser(browser);
        window.focus();
        window.gBrowser.selectedTab = tab;
        if (ownTab && ownTab !== tab && !browser.canGoBack && !ownTab.pinned) {
          own.removeTab(ownTab, { animate: false });
        }
        return true;
      }
    }
    return false;
  }

  async #addBookmark({ url: text, title }) {
    const url = webURL(text);
    if (!url) {
      return { added: false, reason: "address" };
    }
    const { bookmarks } = lazy.PlacesUtils;
    if (await bookmarks.fetch({ url })) {
      return { added: false, reason: "exists" };
    }
    await bookmarks.insert({
      parentGuid: await lazy.PlacesUIUtils.defaultParentGuid,
      url,
      title: (typeof title == "string" && title.trim()) || url.hostname,
    });
    return { added: true };
  }

  // Every bookmark of the address: the page shows an address once.
  async #removeBookmark(text) {
    const url = webURL(text);
    if (!url) {
      return false;
    }
    const guids = [];
    await lazy.PlacesUtils.bookmarks.fetch({ url }, b => guids.push(b.guid));
    for (const guid of guids) {
      await lazy.PlacesUtils.bookmarks.remove(guid);
    }
    return !!guids.length;
  }
}

// A name for a tab that lasts as long as it does.
const tabIds = new WeakMap();
let lastTabId = 0;
function tabId(tab) {
  if (!tabIds.has(tab)) {
    tabIds.set(tab, ++lastTabId);
  }
  return tabIds.get(tab);
}

// The tab's own icon, or the one Places keeps for a tab not loaded yet.
async function iconFor({ url, icon }) {
  try {
    let data = icon;
    if (!data.startsWith("data:image/")) {
      const kept = await lazy.PlacesUtils.favicons.getFaviconForPage(
        Services.io.newURI(url),
        32
      );
      data = kept?.dataURI?.spec ?? "";
    }
    return data.length <= MAX_ICON_CHARS ? data : "";
  } catch (e) {
    return "";
  }
}
