// Bloom's overlay window is transparent wherever its page draws nothing.
// Gecko decides both of these when it creates a window, so they are set for
// the whole shell profile. The desktop window paints its own opaque
// background either way.
user_pref("mozilla.widget.use-argb-visuals", true);
user_pref("browser.tabs.allow_transparent_browser", true);
