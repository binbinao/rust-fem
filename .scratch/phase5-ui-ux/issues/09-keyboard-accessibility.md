# 5-09: Keyboard shortcuts and accessibility audit

**Status:** ready-for-agent

**Blocked by:** 5-02, 5-03, 5-04, 5-05, 5-06, 5-07, 5-08

**What to build:**
Apply the global keyboard and accessibility baseline across the redesigned GUI: standard shortcuts, focus order/visible focus rings, accessible names and non-color-only status indicators.

**Acceptance criteria:**
- [ ] Shortcuts work: Mod+N/O/S/Shift+S, Mod+1..4 step switching, F fit view, Esc close modal/cancel viewport target pick.
- [ ] All interactive controls have accessible names and logical keyboard/tab focus order; focus ring is visible in Dark and Light themes.
- [ ] Status/severity/blocked/selected states use text/icon/badge cues in addition to color.
- [ ] Disabled actions expose reasons through visible context/blocker surface and tooltips.
- [ ] Tests cover shortcut dispatch, modal/pick cancellation, focusable/accessibility metadata and theme focus visibility.
