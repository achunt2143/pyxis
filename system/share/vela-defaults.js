// Pyxis's defaults for vela, over Firefox's own, in every profile: the shell,
// the apps and the browser. Installed as browser/defaults/preferences/00-pyxis.js,
// since Gecko reads that folder in reverse order and the last file wins.
//
// What this turns off is Mozilla steering a Firefox install: experiments,
// studies, sponsored tiles, usage reports, and asking to be the default
// browser. What stays on is what keeps people safe: Remote Settings carries
// the certificate revocations and blocklists.

// Experiments, rollouts and studies.
pref("app.normandy.enabled", false);
pref("app.normandy.api_url", "");
pref("app.shield.optoutstudies.enabled", false);
pref("nimbus.rollouts.enabled", false);
pref("browser.discovery.enabled", false);
pref("extensions.getAddons.cache.enabled", false);

// Usage reports.
pref("datareporting.healthreport.uploadEnabled", false);
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("datareporting.usage.uploadEnabled", false);
pref("browser.search.serpEventTelemetryCategorization.enabled", false);

// Sponsored tiles, and looking up which country the machine is in.
pref("browser.topsites.contile.enabled", false);
pref("browser.region.update.enabled", false);
pref("browser.region.network.url", "");

// Firefox's welcome, messages and backup, and "make me your default browser".
pref("browser.aboutwelcome.enabled", false);
pref("browser.shell.checkDefaultBrowser", false);
pref("browser.backup.enabled", false);

// DRM and video-call codecs are fetched from Google and Cisco for each profile,
// and web push holds a connection open for each: only the browser needs them
// (Nova turns both back on in its profile, and
// DRM for an app with the `media` permission).
pref("media.gmp-manager.updateEnabled", false);
pref("media.gmp-provider.enabled", false);
pref("dom.push.connection.enabled", false);

// Every app is a vela of its own: only the browser asks whether the network
// has a sign-in page (Nova turns it back on in the browser's profile).
pref("network.captive-portal-service.enabled", false);
pref("network.connectivity-service.enabled", false);

// Vela's window (browser/themes/shared/pyxis-window.css): the extensions button
// only when an extension needs it (the menu has the rest), no Firefox account
// button, and tabs that stay wide enough to read under the next one's corner.
pref("extensions.unifiedExtensions.button.always_visible", false);
pref("identity.fxaccounts.toolbar.enabled", false);
pref("browser.tabs.tabMinWidth", 100);

// F7 asked about "caret browsing" (a text cursor on web pages), by accident far
// more often than not. The setting itself stays, in the browser's settings.
pref("accessibility.browsewithcaret_shortcut.enabled", false);
