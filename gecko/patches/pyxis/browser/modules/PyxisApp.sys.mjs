/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// An app's window is the app, not a browser with one page in it. This turns
// off what Firefox would add: for every app, and for the desktop, whose lock
// screen is such a window too. The browser never comes here.
//
// The developer tools matter most: F12 opened them on the lock screen, where
// their console has everything the desktop may do and asks for no password.

// Set as defaults for the run, so a profile keeps none of them.
const PREFS = {
  // F12 and its relatives, "Inspect", and the browser console.
  "devtools.policy.disabled": true,
  // Offering to save, fill in or make up passwords, and remembering what was
  // typed into other fields. A Pyxis password belongs to Echo or the network.
  "signon.rememberSignons": false,
  "signon.autofillForms": false,
  "signon.generation.enabled": false,
  "signon.firefoxRelay.feature": "disabled",
  "browser.formfill.enable": false,
  "extensions.formautofill.addresses.enabled": false,
  "extensions.formautofill.creditCards.enabled": false,
  // "/" and "'" open the find bar.
  "accessibility.typeaheadfind.manual": false,
};

const FULLSCREEN_KEYS = new Set([
  "key_enterFullScreen",
  "key_exitFullScreen",
  "key_enterFullScreen_compat",
  "key_exitFullScreen_compat",
]);

// The right-click menu is for text: these, and the spelling entries.
const MENU_ITEMS = new Set([
  "context-undo",
  "context-redo",
  "context-sep-redo",
  "context-cut",
  "context-copy",
  "context-paste",
  "context-paste-no-formatting",
  "context-delete",
  "context-selectall",
  "context-copylink",
  "context-copyemail",
  "context-copyphone",
]);

function keepMenuItem(item) {
  return (
    MENU_ITEMS.has(item.id) ||
    item.id.startsWith("spell-") ||
    item.classList.contains("spell-suggestion")
  );
}

export const PyxisApp = {
  /** Before the app's window opens. */
  setDefaults() {
    const defaults = Services.prefs.getDefaultBranch("");
    for (const [name, value] of Object.entries(PREFS)) {
      if (typeof value == "boolean") {
        defaults.setBoolPref(name, value);
      } else {
        defaults.setStringPref(name, value);
      }
    }
  },

  /**
   * From the window's delayed startup, when Firefox has added its last keys.
   *
   * @param {ChromeWindow} win
   * @param {boolean} shell  The desktop's own windows are always full screen.
   */
  start(win, shell) {
    const { document, gBrowser } = win;

    // Cut, copy and paste are in a list of their own (editMenuKeys).
    for (const key of document.querySelectorAll("#mainKeyset > key")) {
      if (shell || !FULLSCREEN_KEYS.has(key.id)) {
        key.setAttribute("disabled", "true");
      }
    }
    // Keys that are in no list: F7 (caret browsing), and Ctrl+F4, which closes
    // the tab and with it the window.
    for (const type of ["keydown", "keypress"]) {
      document.removeEventListener(type, gBrowser, { mozSystemGroup: true });
    }

    // After Firefox's own listener, which decides what applies here.
    const menu = document.getElementById("contentAreaContextMenu");
    menu.addEventListener("popupshowing", event => {
      if (event.target != menu || event.defaultPrevented) {
        return;
      }
      // Nothing to cut, copy or paste here: no menu, as beside a button.
      const on = win.gContextMenu;
      if (!(on.onTextInput || on.onEditable || on.isContentSelected || on.onLink)) {
        event.preventDefault();
        return;
      }
      let last = null;
      for (const item of menu.children) {
        if (!keepMenuItem(item)) {
          item.hidden = true;
        }
        if (item.hidden) {
          continue;
        }
        if (item.localName == "menuseparator") {
          // None first, none last, no two together.
          item.hidden = !last || last.localName == "menuseparator";
        }
        if (!item.hidden) {
          last = item;
        }
      }
      if (last?.localName == "menuseparator") {
        last.hidden = true;
      }
    });
  },
};
