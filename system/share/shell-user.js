// Pyxis shell rendering prefs -- see scripts/create-rootfs.sh.
user_pref("gfx.webrender.all", true);
user_pref("gfx.webrender.software", false);
user_pref("gfx.webrender.compositor", false);
user_pref("gfx.webrender.compositor.force-enabled", false);
user_pref("layers.gpu-process.enabled", false);
user_pref("media.gpu-process-decoder", false);
user_pref("dom.ipc.processCount", 1);
user_pref("browser.tabs.remote.autostart", false);
// Quiet non-fatal a11y/dbus autolaunch noise seen in the boot log.
user_pref("accessibility.force_disabled", 1);
// Installed apps make sound the way native apps do, without first needing a
// click. Firefox's default (media.autoplay.default = 1) blocks audible
// autoplay to protect people from arbitrary websites. A pyxis:// app is
// installed software, though, and a timer, chat or game app that could not
// play a sound until touched would simply be broken. Web Audio has its own
// switch for the same policy.
user_pref("media.autoplay.default", 0);
user_pref("media.autoplay.block-webaudio", false);
// Single-purpose app window: never crash-restore a prior session as a normal
// browser window (kept in lockstep with nova.rs's write_profile_prefs).
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("browser.sessionstore.max_resumed_crashes", 0);
// Never fall into automatic safe mode: an app closed during start-up counts as
// a start-up crash, and past 3 a chromeless vela exits at once, for good.
user_pref("toolkit.startup.max_resumed_crashes", -1);
user_pref("browser.startup.page", 0);
// Avoid building a hidden about:newtab alongside the first app frames.
user_pref("browser.newtab.preload", false);
// No WebExtensions in a single-purpose profile. Its hidden background-page
// host (chrome://extensions/content/dummy.xhtml) maps as a real Wayland
// toplevel here, with no pyxisApp stamp, so it reaches Evo as vela's default
// `vela-default` app id -- which AppHost then synthesizes a phantom session
// for, and which can present as a GTK-decorated window over the real kiosk
// one. Safe because the window.pyxis bridge is a compiled-in JSWindowActor
// (PyxisBridge), not an extension. Kept in lockstep with nova.rs's
// write_profile_prefs.
user_pref("extensions.autoDisableScopes", 15);
user_pref("extensions.enabledScopes", 0);
user_pref("extensions.installDistroAddons", false);
user_pref("extensions.systemAddon.update.enabled", false);
user_pref("xpinstall.enabled", false);
// Suppress ESR release-channel telemetry/data-reporting infobar on first paint.
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
user_pref("datareporting.healthreport.uploadEnabled", false);
user_pref("toolkit.telemetry.reportingpolicy.firstRun", false);
// The profile is in memory and lasts one run (prepare-shell-profile), so
// nothing is cached to it twice. The shell loads only Pyxis's own pages, so it
// has no use for the lists of dangerous websites; the browser keeps them.
user_pref("browser.cache.disk.enable", false);
user_pref("browser.safebrowsing.malware.enabled", false);
user_pref("browser.safebrowsing.phishing.enabled", false);
user_pref("browser.safebrowsing.downloads.enabled", false);
user_pref("browser.safebrowsing.blockedURIs.enabled", false);
user_pref("browser.safebrowsing.provider.mozilla.updateURL", "");
user_pref("browser.pagethumbnails.capturing_disabled", true);
