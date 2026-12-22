/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// What Vela's window needs beyond its style sheet (skin/pyxis-window.css):
//
// - `pyxiswindow` on the root, which turns that style sheet on;
// - light or dark as the desktop is (PyxisLook.sys.mjs, `pyxis.theme`);
// - `pyxisstart` on the root while the start page is in front and the address
//   bar is not wanted, so there is one search box and not two;
// - a new tab in the window's light or dark from its first frame, blank page
//   included. Only the start page's tab: a website is told what it always was;
// - DuckDuckGo as the first search engine, which the start page uses too.
//
// browser-init.js calls init() for every window that isn't an app's, and only
// in a profile with `pyxis.newtab.url` (Nova writes it for the browser).

const lazy = {};

ChromeUtils.defineESModuleGetters(lazy, {
  PrivateBrowsingUtils: "resource://gre/modules/PrivateBrowsingUtils.sys.mjs",
  PyxisLinks: "resource:///modules/PyxisLinks.sys.mjs",
  PyxisLook: "resource:///modules/PyxisLook.sys.mjs",
  SearchService: "moz-src:///toolkit/components/search/SearchService.sys.mjs",
});

const SEARCH_ENGINE = "DuckDuckGo";
const SEARCH_DONE_PREF = "pyxis.search.defaultSet";

let searchStarted = false;

// Once per profile, and never over a choice the user made.
async function setFirstSearchEngine() {
  if (searchStarted || Services.prefs.getBoolPref(SEARCH_DONE_PREF, false)) {
    return;
  }
  searchStarted = true;
  try {
    const search = lazy.SearchService;
    await search.init();
    const current = await search.getDefault();
    const wanted = search.getEngineByName(SEARCH_ENGINE);
    if (wanted && current?.name == search.appDefaultEngine?.name) {
      await search.setDefault(wanted, search.CHANGE_REASON.UNKNOWN);
      await search.setDefaultPrivate(wanted, search.CHANGE_REASON.UNKNOWN);
    }
    Services.prefs.setBoolPref(SEARCH_DONE_PREF, true);
  } catch (e) {
    console.error("pyxis: search engine", e);
  }
}

export const PyxisWindow = {
  /** From onBeforeInitialXULLayout, so the first paint is already right. */
  init(win) {
    win.document.documentElement.setAttribute("pyxiswindow", "true");
    const theme = () => this._setTheme(win);
    theme();
    // Firefox puts the colour scheme back when it applies its theme.
    const observer = { observe: () => win.setTimeout(theme, 0) };
    Services.obs.addObserver(observer, "lightweight-theme-styling-update");
    const { CHANGED } = lazy.PyxisLook;
    const look = { observe: theme };
    Services.obs.addObserver(look, CHANGED);
    win.addEventListener("load", theme, { once: true });
    win.addEventListener(
      "unload",
      () => {
        Services.obs.removeObserver(look, CHANGED);
        Services.obs.removeObserver(
          observer,
          "lightweight-theme-styling-update"
        );
      },
      { once: true }
    );
  },

  /** From delayed startup, when the tabs and the address bar exist. */
  start(win) {
    this._setTheme(win);
    this._watchStartPage(win);
    lazy.PyxisLinks.start();
    setFirstSearchEngine();
  },

  _setTheme(win) {
    // Private windows are always dark, and a theme the user picked decides
    // for itself.
    if (
      win.closed ||
      lazy.PrivateBrowsingUtils.isWindowPrivate(win) ||
      win.document.documentElement.hasAttribute("lwtheme")
    ) {
      return;
    }
    const scheme = lazy.PyxisLook.dark ? "dark" : "light";
    if (win.browsingContext.prefersColorSchemeOverride != scheme) {
      win.browsingContext.prefersColorSchemeOverride = scheme;
    }
  },

  _watchStartPage(win) {
    const { gBrowser, gURLBar } = win;
    const root = win.document.documentElement;
    const startURL = Services.prefs.getStringPref("pyxis.newtab.url", "");
    // Browsers whose start page has loaded and been given the keyboard.
    const ready = new WeakSet();

    // New tabs on their way to it, so the bar isn't shown for a moment first.
    const opening = new WeakSet();

    // What was typed into the bar while the page was still coming.
    const early = new WeakMap();

    const isStart = browser => browser.currentURI?.spec == startURL;
    const isBlank = browser => browser.currentURI?.spec == "about:blank";

    // Tabs told the window's colour scheme, which their blank page and the
    // start page's own background follow.
    const toned = new WeakSet();
    const tone = browser => {
      const context = browser.browsingContext;
      if (!context) {
        return;
      }
      const dark =
        lazy.PrivateBrowsingUtils.isWindowPrivate(win) || lazy.PyxisLook.dark;
      toned.add(browser);
      context.prefersColorSchemeOverride = dark ? "dark" : "light";
    };
    const untone = browser => {
      if (toned.delete(browser) && browser.browsingContext) {
        browser.browsingContext.prefersColorSchemeOverride = "none";
      }
    };
    const look = {
      observe: () => gBrowser.browsers.filter(b => toned.has(b)).forEach(tone),
    };
    Services.obs.addObserver(look, lazy.PyxisLook.CHANGED);
    // Firefox keeps a new tab's own address as typed until its page arrives.
    const empty = browser =>
      (!browser.userTypedValue || browser.userTypedValue == startURL) &&
      !gURLBar.value;

    const update = () => {
      const browser = gBrowser.selectedBrowser;
      const hide =
        empty(browser) &&
        (isStart(browser)
          ? !gURLBar.focused || !ready.has(browser)
          : opening.has(browser));
      root.toggleAttribute("pyxisstart", hide);
    };

    // Firefox empties or selects the bar when a new tab's address lands, which
    // eats what was typed by then: put it back, with the caret after it.
    const keepTyping = () => {
      const browser = gBrowser.selectedBrowser;
      const text = early.get(browser);
      if (!text || ready.has(browser) || !gURLBar.focused) {
        return;
      }
      const field = gURLBar.inputField;
      if (field.value != text) {
        gURLBar.value = text;
        browser.userTypedValue = text;
      }
      field.setSelectionRange(text.length, text.length);
    };

    // A new tab starts with the keyboard in the address bar. Once the page is
    // there, its own search box takes it, unless typing has already begun.
    const loaded = browser => {
      if (browser != gBrowser.selectedBrowser || ready.has(browser)) {
        return;
      }
      keepTyping();
      if (gURLBar.focused && empty(browser)) {
        browser.focus();
      }
      ready.add(browser);
      update();
    };

    const listener = {
      onLocationChange(browser, progress, _request, _uri, flags) {
        if (
          progress.isTopLevel &&
          !(flags & Ci.nsIWebProgressListener.LOCATION_CHANGE_SAME_DOCUMENT)
        ) {
          ready.delete(browser);
          if (isStart(browser)) {
            tone(browser);
          } else if (!isBlank(browser)) {
            untone(browser);
          }
        }
        update();
      },
      onStateChange(browser, progress, request, flags) {
        if (!progress.isTopLevel) {
          return;
        }
        if (flags & Ci.nsIWebProgressListener.STATE_START) {
          // Before a website's first byte, so it never sees the tone.
          const next = request instanceof Ci.nsIChannel && request.URI.spec;
          if (next && next != startURL && next != "about:blank") {
            untone(browser);
          }
        }
        if (flags & Ci.nsIWebProgressListener.STATE_STOP) {
          // The blank page a new tab starts with also stops.
          if (!isBlank(browser)) {
            opening.delete(browser);
          }
          if (isStart(browser)) {
            loaded(browser);
          } else {
            update();
          }
        }
      },
    };
    gBrowser.addTabsProgressListener(listener);
    const newTab = {
      observe(subject) {
        subject?.wrappedJSObject?.then?.(browser => {
          if (browser?.documentGlobal == win && !isStart(browser)) {
            opening.add(browser);
            tone(browser);
            update();
          }
        });
      },
    };
    Services.obs.addObserver(newTab, "browser-open-newtab-start");
    gBrowser.tabContainer.addEventListener("TabSelect", () => {
      const browser = gBrowser.selectedBrowser;
      if (isStart(browser) && !browser.webProgress?.isLoadingDocument) {
        loaded(browser);
      }
      update();
    });
    gURLBar.inputField.addEventListener("input", () => {
      const browser = gBrowser.selectedBrowser;
      if (!ready.has(browser)) {
        early.set(browser, gURLBar.inputField.value);
      }
    });
    gURLBar.inputField.addEventListener("SetURI", () => {
      keepTyping();
      Services.tm.dispatchToMainThread(keepTyping);
    });
    for (const type of ["focusin", "focusout", "input", "SetURI"]) {
      gURLBar.addEventListener(type, () => win.setTimeout(update, 0));
    }
    win.addEventListener(
      "unload",
      () => {
        gBrowser.removeTabsProgressListener(listener);
        Services.obs.removeObserver(newTab, "browser-open-newtab-start");
        Services.obs.removeObserver(look, lazy.PyxisLook.CHANGED);
      },
      { once: true }
    );
    if (isStart(gBrowser.selectedBrowser)) {
      tone(gBrowser.selectedBrowser);
    }
    if (
      isStart(gBrowser.selectedBrowser) &&
      !gBrowser.selectedBrowser.webProgress?.isLoadingDocument
    ) {
      loaded(gBrowser.selectedBrowser);
    }
    update();
  },
};
