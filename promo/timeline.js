/**
 * Pyxis — Config-Driven Promo & Optical Boot Timeline Controller
 * Loads ./promo.config.json (or ?config=<path>) and synchronizes audio, video, and CSS motion.
 */
(() => {
  "use strict";

  const FLOW_MP3_PADDING_SEC = 0.0255; // fallback trim for LAME CBR MP3 encoder delay
  const FULLSCREEN_SETTLE_MS = 320;
  const ORBIT_BASE_DEG = [-150, -30, 90];
  const DEG_TO_RAD = Math.PI / 180;

  const DEFAULT_CONFIG = {
    schemaVersion: 1,
    release: {
      id: "alpha6",
      name: "PYXIS",
      version: "ALPHA 6",
      stingTitle: "PYXIS ALPHA 6",
      bootWordmark: "PYXIS",
      tagline: "A desktop that behaves like light.",
    },
    timing: {
      bpm: 135,
      durationSec: 36.0,
      stingAtSec: 30.0,
      finaleLeadBeats: 2,
      trackFadeStartSec: 33.5,
      bootOnlyDurationSec: 5.45,
      videoCrossfadeMs: 320,
      titleFlashBeats: 5.5,
    },
    audio: {
      boot: {
        webPath: "./audio/boot.mp3",
        fadeStartSec: 3.7,
        endSec: 4.0,
        flowClicks: [0.0, 0.09, 0.17, 0.24, 0.3, 0.35, 0.4, 0.44, 0.48, 0.52, 0.56, 0.6],
        bloomStartSec: 0.58,
      },
      track: {
        webPath: "./audio/promo_track_135bpm.mp3",
        startSec: 4.0,
      },
      sfx: [
        {
          id: "notif",
          webPath: "./audio/notification.wav",
        },
      ],
    },
    scenes: [
      {
        id: "bloom",
        label: "THE KICK",
        startSec: 4.0,
        webPath: "./video/01_app_bloom.mp4",
        startOffsetSec: 0.0,
        loop: false,
        title: "A DESKTOP...",
        borderColor: "#eab308",
        ambientStops: [
          { pos: 0.0, color: "#eab308", alpha: 0.22 },
          { pos: 0.36, color: "#0284c7", alpha: 0.16 },
          { pos: 0.68, color: "#0d1d33", alpha: 0.1 },
          { pos: 0.98, color: "#05060a", alpha: 0.0 },
        ],
      },
      {
        id: "drag",
        label: "LUMEN MOTION",
        startSec: 10.0,
        webPath: "./video/02_lumen_drag.mp4",
        startOffsetSec: 0.0,
        loop: true,
        title: "...THAT BEHAVES LIKE LIGHT.",
        borderColor: "#d97706",
        ambientStops: [
          { pos: 0.0, color: "#d97706", alpha: 0.24 },
          { pos: 0.36, color: "#f0607a", alpha: 0.16 },
          { pos: 0.68, color: "#3a2448", alpha: 0.1 },
          { pos: 0.98, color: "#05060a", alpha: 0.0 },
        ],
      },
      {
        id: "daylight",
        label: "REAL TIME",
        startSec: 18.0,
        webPath: "./video/03_daylight_timelapse.mp4",
        startOffsetSec: 2.0,
        loop: false,
        title: "REAL TIME. REAL DAY.",
        borderColor: "#69cdff",
        ambientStops: [
          { pos: 0.0, color: "#69cdff", alpha: 0.22 },
          { pos: 0.38, color: "#764ba2", alpha: 0.16 },
          { pos: 0.7, color: "#0c1322", alpha: 0.12 },
          { pos: 0.98, color: "#05060a", alpha: 0.0 },
        ],
      },
      {
        id: "terminal",
        label: "THE MATERIAL",
        startSec: 24.0,
        webPath: "./video/04_terminal_ui.mp4",
        startOffsetSec: 0.0,
        loop: true,
        title: null,
        borderColor: "#34d399",
        ambientStops: [
          { pos: 0.0, color: "#34d399", alpha: 0.22 },
          { pos: 0.38, color: "#69cdff", alpha: 0.12 },
          { pos: 0.7, color: "#090b10", alpha: 0.1 },
          { pos: 0.98, color: "#05060a", alpha: 0.0 },
        ],
        buttonOverlay: {
          label: "SYSTEMD",
          activeAtSec: 26.0,
          sfxId: "notif",
        },
      },
    ],
  };

  // DOM References
  const stage = document.getElementById("stage");
  const videoLayer = document.getElementById("videoLayer");
  const audioPool = document.getElementById("audioPool");
  const startOverlay = document.getElementById("startOverlay");
  const startEyebrow = document.getElementById("startEyebrow");
  const startBtn = document.getElementById("startBtn");
  const autoFullscreen = document.getElementById("autoFullscreen");
  const sequenceModeSelect = document.getElementById("sequenceMode");
  const optPromoMode = document.getElementById("optPromoMode");
  const optBootMode = document.getElementById("optBootMode");
  const playbackSpeedSelect = document.getElementById("playbackSpeed");
  const preloadStatus = document.getElementById("preloadStatus");

  const scrimLayer = document.getElementById("scrimLayer");
  const impactFlash = document.getElementById("impactFlash");
  const stingBackdrop = document.getElementById("stingBackdrop");
  const cinemaViewport = document.getElementById("cinemaViewport");
  const cinemaGlint = document.getElementById("cinemaGlint");
  const flowAura = document.getElementById("flowAura");
  const flowPadGlow = document.getElementById("flowPadGlow");
  const flowCoreOrb = document.getElementById("flowCoreOrb");
  const flowRingPrimary = document.getElementById("flowRingPrimary");
  const flowRingShimmer = document.getElementById("flowRingShimmer");
  const flowMotes = Array.from(document.querySelectorAll("#flowMotes .flow-mote"));
  const remochiShapes = document.getElementById("remochiShapes");
  const bootWordmarkText = document.getElementById("bootWordmarkText");

  const shapeSlots = [
    remochiShapes.querySelector(".remochi-slot--triangle"),
    remochiShapes.querySelector(".remochi-slot--square"),
    remochiShapes.querySelector(".remochi-slot--circle"),
  ];
  const shapeHalos = [
    remochiShapes.querySelector(".remochi-halo--triangle"),
    remochiShapes.querySelector(".remochi-halo--square"),
    remochiShapes.querySelector(".remochi-halo--circle"),
  ];
  const shapeRipples = [
    remochiShapes.querySelector(".remochi-ripple--triangle"),
    remochiShapes.querySelector(".remochi-ripple--square"),
    remochiShapes.querySelector(".remochi-ripple--circle"),
  ];

  const titleText = document.getElementById("titleText");
  const remochiOverlay = document.getElementById("remochiOverlay");
  const systemdPulse = document.getElementById("systemdPulse");
  const systemdBtn = document.getElementById("systemdBtn");
  const overlayLabel = document.getElementById("overlayLabel");

  const debugHud = document.getElementById("debugHud");
  const hudTime = document.getElementById("hudTime");
  const hudBeat = document.getElementById("hudBeat");
  const hudCue = document.getElementById("hudCue");

  // Active Config-Derived State
  let activeConfig = null;
  let bpm = 135;
  let beatMs = 60000 / 135;
  let videoCrossfadeMs = 320;
  let flashDurationMs = Math.round(beatMs * 5.5);
  let stingAtMs = 30000;
  let finaleBuildupMs = 29111;
  let fadeOutStartMs = 33500;
  let sequenceEndMs = 36000;
  let bootOnlyEndMs = 5450;
  let bootFadeStartSec = 3.7;
  let bootEndSec = 4.0;
  let kickCueId = "scene:bloom";
  let flowClicks = DEFAULT_CONFIG.audio.boot.flowClicks;
  let flowBloomStart = DEFAULT_CONFIG.audio.boot.bloomStartSec;

  const videos = {};
  const sceneMap = {};
  const sfxAudio = {};
  const audio = { boot: null, track: null };
  let promoTimeline = [];
  let bootTimeline = [];

  // Runtime Playback State
  let audioCtx = null;
  let bootBuffer = null;
  let bootLeadingOffsetSec = FLOW_MP3_PADDING_SEC;
  let bootRawBytesPromise = null;
  let bootSource = null;
  let bootGain = null;
  let bootStartCtxTime = 0;

  let rafId = null;
  let startTime = 0;
  let playbackSpeed = 1;
  let isBootOnly = false;
  let isRunning = false;
  let isSettlingFullscreen = false;
  let activeVideo = null;
  let currentCueLabel = "READY";
  let initPromise = null;
  const firedCues = new Set();
  const pendingTimers = new Set();

  // Math Helpers
  function clamp01(v) {
    return v < 0 ? 0 : v > 1 ? 1 : v;
  }

  function smoothstep(v) {
    const x = clamp01(v);
    return x * x * (3 - 2 * x);
  }

  function easeOutCubic(v) {
    const x = clamp01(v);
    return 1 - Math.pow(1 - x, 3);
  }

  function easeInOutCubic(v) {
    const x = clamp01(v);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  }

  function easeOutQuint(v) {
    const x = clamp01(v);
    return 1 - Math.pow(1 - x, 5);
  }

  function formatShortTime(sec) {
    const clamped = Math.max(0, Number(sec) || 0);
    const mins = Math.floor(clamped / 60);
    const rem = clamped - mins * 60;
    const whole = Math.round(rem);
    if (Math.abs(rem - whole) < 0.05) {
      return `${mins}:${String(whole).padStart(2, "0")}`;
    }
    return `${mins}:${rem.toFixed(1).padStart(4, "0")}`;
  }

  function hexToRgbaCss(hex, alpha) {
    const clean = String(hex || "#ffffff").trim().replace(/^#/, "");
    const full =
      clean.length === 3
        ? clean
            .split("")
            .map((ch) => ch + ch)
            .join("")
        : clean;
    const r = Number.parseInt(full.slice(0, 2), 16) || 0;
    const g = Number.parseInt(full.slice(2, 4), 16) || 0;
    const b = Number.parseInt(full.slice(4, 6), 16) || 0;
    const a = Number(alpha ?? 1).toFixed(2);
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  }

  function buildAmbientGradient(stops) {
    if (!Array.isArray(stops) || stops.length === 0) {
      return "radial-gradient(circle closest-side at 50% 50%, rgba(105, 205, 255, 0.22) 0%, rgba(5, 6, 10, 0) 98%)";
    }
    const parts = stops.map(
      (s) => `${hexToRgbaCss(s.color, s.alpha)} ${(Number(s.pos) * 100).toFixed(0)}%`
    );
    return `radial-gradient(circle closest-side at 50% 50%, ${parts.join(", ")})`;
  }

  /**
   * Track setTimeout handles so resetSequence() cancels everything cleanly.
   */
  function scheduleTimeout(fn, delayMs) {
    const id = window.setTimeout(() => {
      pendingTimers.delete(id);
      fn();
    }, delayMs);
    pendingTimers.add(id);
    return id;
  }

  function clearPendingTimers() {
    for (const id of pendingTimers) {
      window.clearTimeout(id);
    }
    pendingTimers.clear();
  }

  /**
   * Scan first 120ms of decoded AudioBuffer in 1ms blocks to find exact first non-silent sample.
   */
  function detectLeadingSilenceSec(buffer) {
    if (!buffer || buffer.length === 0) return 0;
    const sr = buffer.sampleRate;
    const ch0 = buffer.getChannelData(0);
    const ch1 = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : ch0;
    const win = Math.max(1, Math.floor(sr * 0.001));
    const maxSamples = Math.min(buffer.length - win, Math.floor(sr * 0.12));

    for (let i = 0; i < maxSamples; i += win) {
      let sumSq = 0;
      for (let j = 0; j < win; j += 1) {
        const s = 0.5 * (ch0[i + j] + ch1[i + j]);
        sumSq += s * s;
      }
      const rms = Math.sqrt(sumSq / win);
      if (rms > 0.008) {
        return i / sr;
      }
    }
    return 0;
  }

  /**
   * Pre-fetch configured boot audio bytes once so AudioContext can decode immediately on user gesture.
   */
  function prefetchBootAudioBytes() {
    if (bootRawBytesPromise || typeof window.fetch !== "function" || !activeConfig) return;
    const bootWebPath = activeConfig.audio.boot.webPath || "./audio/boot.mp3";
    bootRawBytesPromise = window
      .fetch(bootWebPath)
      .then((resp) => (resp.ok ? resp.arrayBuffer() : null))
      .catch(() => null);
  }

  /**
   * Initialize Web Audio API context and decode boot audio if available.
   */
  async function ensureAudioReady() {
    const AudioContextCtor = window.AudioContext || window.webkitAudioContext;
    if (!AudioContextCtor) return;
    if (!audioCtx) {
      audioCtx = new AudioContextCtor();
    }
    if (audioCtx.state === "suspended") {
      try {
        await audioCtx.resume();
      } catch (_) {
        // Ignore
      }
    }
    if (!bootBuffer && bootRawBytesPromise) {
      try {
        const raw = await bootRawBytesPromise;
        if (raw) {
          bootBuffer = await audioCtx.decodeAudioData(raw.slice(0));
          bootLeadingOffsetSec = detectLeadingSilenceSec(bootBuffer);
        }
      } catch (_) {
        bootBuffer = null;
      }
    }
  }

  /**
   * Start boot sound with exact leading padding trimmed and playbackRate matched.
   */
  function startFlowAudio(speed) {
    stopFlowAudio();

    if (audioCtx && bootBuffer) {
      bootGain = audioCtx.createGain();
      bootGain.gain.setValueAtTime(1.0, audioCtx.currentTime);
      bootGain.connect(audioCtx.destination);

      bootSource = audioCtx.createBufferSource();
      bootSource.buffer = bootBuffer;
      bootSource.playbackRate.value = speed;
      bootSource.connect(bootGain);

      bootStartCtxTime = audioCtx.currentTime;
      bootSource.start(bootStartCtxTime, bootLeadingOffsetSec);
      return;
    }

    if (!audio.boot) return;
    audio.boot.pause();
    audio.boot.currentTime = FLOW_MP3_PADDING_SEC;
    audio.boot.volume = 1;
    audio.boot.playbackRate = speed;
    const p = audio.boot.play();
    if (p && typeof p.catch === "function") {
      p.catch(() => {});
    }
  }

  function setFlowAudioVolume(vol) {
    const v = clamp01(vol);
    if (bootGain && audioCtx) {
      bootGain.gain.setTargetAtTime(v, audioCtx.currentTime, 0.015);
    } else if (audio.boot) {
      audio.boot.volume = v;
    }
  }

  function stopFlowAudio() {
    if (bootSource) {
      try {
        bootSource.stop();
      } catch (_) {
        // Ignore already stopped
      }
      bootSource.disconnect();
      bootSource = null;
    }
    if (bootGain) {
      bootGain.disconnect();
      bootGain = null;
    }
    if (audio.boot) {
      audio.boot.pause();
      audio.boot.currentTime = 0;
      audio.boot.volume = 1;
    }
  }

  /**
   * Play an HTMLAudioElement from the beginning, matching active playbackSpeed.
   */
  function playAudio(el, volume = 1, speed = 1) {
    if (!el) return;
    el.pause();
    el.currentTime = 0;
    el.volume = volume;
    el.playbackRate = speed;
    const p = el.play();
    if (p && typeof p.catch === "function") {
      p.catch(() => {});
    }
  }

  /**
   * Clear all JS-driven inline transforms & opacities on Flow/Boot elements.
   */
  function clearFlowInlineStyles() {
    flowPadGlow.style.opacity = "";
    flowPadGlow.style.transform = "";
    flowCoreOrb.style.opacity = "";
    flowCoreOrb.style.transform = "";
    flowRingPrimary.style.opacity = "";
    flowRingPrimary.style.transform = "";
    flowRingShimmer.style.opacity = "";
    flowRingShimmer.style.transform = "";
    bootWordmarkText.style.opacity = "";
    bootWordmarkText.style.transform = "";

    for (let i = 0; i < flowMotes.length; i += 1) {
      flowMotes[i].style.opacity = "";
      flowMotes[i].style.transform = "";
    }

    for (let i = 0; i < 3; i += 1) {
      if (shapeSlots[i]) {
        shapeSlots[i].style.opacity = "";
        shapeSlots[i].style.transform = "";
      }
      if (shapeHalos[i]) {
        shapeHalos[i].style.opacity = "";
        shapeHalos[i].style.transform = "";
      }
      if (shapeRipples[i]) {
        shapeRipples[i].style.opacity = "";
        shapeRipples[i].style.transform = "";
      }
    }
  }

  /**
   * 3-Act Cinematic Optical Boot Choreography locked to pyxis_flow:
   * - Act I   (0.00s -> 0.58s): 12-step 360° orbital escapement spiraling to (0,0) singularity
   * - Fusion  (0.48s -> 0.92s): shapes coalesce into #flowCoreOrb & morph out horizontally
   * - Act II  (0.58s -> 1.35s): liquid-light separation into wide stereo trio + twin rings + motes
   * - Act III (1.35s -> end): buoyant release (+ boot wordmark in boot mode)
   */
  function renderFlowFrame(tSec, bootOnlyMode) {
    const t = Math.max(0, tSec);
    const bt = Math.max(0, t - flowBloomStart);
    const fadeStart = Math.max(2.0, bootOnlyEndMs / 1000 - 0.8);
    const bootFadeOut = bootOnlyMode ? 1 - smoothstep((t - fadeStart) / 0.7) : 1;

    // Act I: N-step accelerating orbital escapement spiraling to (0,0)
    const stepDeg = 360 / Math.max(1, flowClicks.length);
    let ratchetAngleDeg = 0;
    for (let i = 0; i < flowClicks.length; i += 1) {
      const dt = t - flowClicks[i];
      if (dt >= 0) {
        ratchetAngleDeg += stepDeg * easeOutCubic(clamp01(dt / 0.052));
      }
    }
    const orbitProgress = ratchetAngleDeg / 360;
    const orbitRadius = 76 * (1 - easeInOutCubic(clamp01(orbitProgress / 0.94)));

    const mergeIn = smoothstep((t - 0.4) / 0.18);
    const emergeOut = smoothstep((t - flowBloomStart) / 0.16);
    const coreDip = Math.sin(clamp01((t - 0.5) / 0.2) * Math.PI);

    const unfurl = t > 0.6 ? easeOutQuint(clamp01((t - 0.6) / 0.66)) : 0;
    const liquidStretch = t > 0.6 ? Math.sin(clamp01((t - 0.6) / 0.48) * Math.PI) : 0;
    const breath = bt > 0 ? Math.sin(clamp01(bt / 0.72) * Math.PI) * 0.08 : 0;
    const rowSpacing = Math.min(112, Math.max(76, window.innerWidth * 0.075));
    const yLift = bootOnlyMode ? -26 * smoothstep(bt / 0.7) : 0;

    let bloomRhodes = 0;
    let bloomPad = 0;
    if (bt > 0) {
      bloomRhodes = Math.min(1, bt / 0.12) * Math.exp(-bt / 1.45);
      bloomPad = smoothstep(bt / 0.6) * Math.exp(-Math.max(0, bt - 0.35) / 1.85);
    }

    const floatBlend = smoothstep((t - 0.8) / 0.58);

    // Central Singularity Fusion Core Orb (strictly isotropic circular scale)
    if (t >= 0.48 && t <= 0.94) {
      if (t <= 0.62) {
        const fIn = smoothstep((t - 0.48) / 0.14);
        const cScale = 0.25 + 1.1 * fIn;
        flowCoreOrb.style.opacity = clamp01(fIn * bootFadeOut).toFixed(4);
        flowCoreOrb.style.transform = `translate3d(0, ${yLift.toFixed(2)}px, 0) scale(${cScale.toFixed(4)})`;
      } else {
        const fOut = smoothstep((t - 0.62) / 0.3);
        const cScale = 1.35 + 0.6 * fOut;
        const cAlpha = (1 - fOut) * bootFadeOut;
        flowCoreOrb.style.opacity = clamp01(cAlpha).toFixed(4);
        flowCoreOrb.style.transform = `translate3d(0, ${yLift.toFixed(2)}px, 0) scale(${cScale.toFixed(4)})`;
      }
    } else {
      flowCoreOrb.style.opacity = "0";
    }

    const baseLevels = [0, 0.44, 0.66, 0.85, 1.0];
    for (let s = 0; s < 3; s += 1) {
      const firstClick = flowClicks[s] ?? 0;
      const baseAngle = (ORBIT_BASE_DEG[s] + ratchetAngleDeg) * DEG_TO_RAD;
      const orbX = Math.cos(baseAngle) * orbitRadius;
      const orbY = Math.sin(baseAngle) * orbitRadius;

      if (t < firstClick) {
        shapeSlots[s].style.opacity = "0";
        shapeSlots[s].style.transform = `translate3d(${orbX.toFixed(2)}px, ${orbY.toFixed(2)}px, 0) scale(0.68)`;
        shapeHalos[s].style.opacity = "0";
        shapeRipples[s].style.opacity = "0";
        continue;
      }

      let baseOpacity = 0;
      let knock = 0;
      let latestClickDt = -1;

      for (let k = 0; k < 4; k += 1) {
        const idx = s + k * 3;
        if (idx >= flowClicks.length) break;
        const dt = t - flowClicks[idx];
        if (dt >= 0) {
          const stepT = smoothstep(dt / 0.026);
          baseOpacity = baseLevels[k] + (baseLevels[k + 1] - baseLevels[k]) * stepT;
          const gainWeight = 0.55 + (idx / flowClicks.length) * 0.45;
          knock += Math.min(1, dt / 0.006) * Math.exp(-dt / 0.056) * gainWeight;
          latestClickDt = dt;
        }
      }

      const clampedKnock = Math.min(1.25, knock);
      const mergeDim = 1 - 0.42 * coreDip * (1 - emergeOut * 0.5);
      const totalOpacity =
        (bt > 0 ? baseOpacity + (1 - baseOpacity) * smoothstep(bt / 0.24) : baseOpacity) *
        mergeDim *
        bootFadeOut;

      const radX = Math.cos(baseAngle) * 12 * clampedKnock * (1 - unfurl) * (1 - mergeIn * 0.5);
      const radY = (Math.sin(baseAngle) * 12 * (1 - unfurl) - 9 * unfurl) * clampedKnock;

      const floatPhases = [0, 1.85, 3.7];
      const floatFreqs = [1.85, 1.62, 1.74];
      const floatY = floatBlend * Math.sin(t * floatFreqs[s] + floatPhases[s]) * 7.5;
      const floatRot =
        floatBlend * Math.sin(t * (floatFreqs[s] * 0.8) + floatPhases[s]) * (s === 1 ? 1.8 : -1.4);

      const targetX = (s - 1) * rowSpacing;
      const targetY = yLift;
      const x = orbX + (targetX - orbX) * unfurl + radX;
      const y = orbY + (targetY - orbY) * unfurl + radY + floatY;

      let spinDeg = 0;
      if (s === 1) {
        for (let k = 0; k < 4; k += 1) {
          const idx = 1 + k * 3;
          if (idx >= flowClicks.length) break;
          const dt = t - flowClicks[idx];
          if (dt >= 0) {
            spinDeg += 22.5 * easeOutCubic(clamp01(dt / 0.055));
          }
        }
      } else if (s === 0) {
        spinDeg = -6 * clampedKnock * (1 - unfurl);
      }

      const baseScale =
        (0.84 + 0.16 * unfurl - 0.16 * coreDip + breath + 0.2 * clampedKnock + 0.05 * bloomPad) *
        (0.95 + 0.05 * bootFadeOut);
      const scaleX = baseScale * (1 + 0.24 * liquidStretch);
      const scaleY = baseScale * (1 - 0.14 * liquidStretch);
      const tilt = spinDeg + floatRot;

      shapeSlots[s].style.opacity = clamp01(totalOpacity).toFixed(4);
      shapeSlots[s].style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) scale(${scaleX.toFixed(4)}, ${scaleY.toFixed(4)}) rotate(${tilt.toFixed(2)}deg)`;

      const haloOpacity = clamp01(
        (clampedKnock * 0.8 + bloomRhodes * 0.36 + bloomPad * 0.34) * bootFadeOut
      );
      const haloScale = 0.72 + 0.36 * clampedKnock + 0.4 * bloomPad;
      shapeHalos[s].style.opacity = haloOpacity.toFixed(4);
      shapeHalos[s].style.transform = `translate3d(0, 0, 0) scale(${haloScale.toFixed(4)})`;

      if (latestClickDt >= 0 && latestClickDt <= 0.24) {
        const rp = latestClickDt / 0.24;
        const rAlpha =
          Math.sin(Math.min(1, rp / 0.18) * (Math.PI / 2)) * (1 - rp) * 0.78 * bootFadeOut;
        const rScale = 0.65 + 1.7 * easeOutCubic(rp);
        shapeRipples[s].style.opacity = clamp01(rAlpha).toFixed(4);
        shapeRipples[s].style.transform = `translate3d(0, 0, 0) scale(${rScale.toFixed(4)})`;
      } else {
        shapeRipples[s].style.opacity = "0";
      }
    }

    if (bt > 0) {
      const padOpacity = clamp01(bloomPad * 0.88 * bootFadeOut);
      const padScale =
        0.74 + 0.44 * smoothstep(bt / 0.75) - 0.1 * smoothstep((bt - 1.2) / 2.6);
      flowPadGlow.style.opacity = padOpacity.toFixed(4);
      flowPadGlow.style.transform = `translate3d(0, ${yLift.toFixed(2)}px, 0) scale(${padScale.toFixed(4)})`;

      const pDur = 2.07;
      if (bt <= pDur) {
        const p = bt / pDur;
        const pAlpha =
          Math.sin(Math.min(1, p / 0.18) * (Math.PI / 2)) * (1 - p) * 0.62 * bootFadeOut;
        const pScale = 0.25 + 2.7 * easeOutCubic(p);
        flowRingPrimary.style.opacity = clamp01(pAlpha).toFixed(4);
        flowRingPrimary.style.transform = `translate3d(0, ${yLift.toFixed(2)}px, 0) scale(${pScale.toFixed(4)})`;
      } else {
        flowRingPrimary.style.opacity = "0";
      }

      const st = bt - 0.11;
      const sDur = 2.21;
      if (st > 0 && st <= sDur) {
        const sp = st / sDur;
        const sAlpha =
          Math.sin(Math.min(1, sp / 0.2) * (Math.PI / 2)) * (1 - sp) * 0.42 * bootFadeOut;
        const sScale = 0.2 + 3.25 * easeOutCubic(sp);
        flowRingShimmer.style.opacity = clamp01(sAlpha).toFixed(4);
        flowRingShimmer.style.transform = `translate3d(0, ${yLift.toFixed(2)}px, 0) scale(${sScale.toFixed(4)})`;
      } else {
        flowRingShimmer.style.opacity = "0";
      }

      const mDur = 2.25;
      for (let m = 0; m < flowMotes.length; m += 1) {
        const delay = m * 0.045;
        const mt = bt - delay;
        if (mt > 0 && mt <= mDur) {
          const mp = mt / mDur;
          const pan = (m / (flowMotes.length - 1)) * 2 - 1;
          const ease = easeOutCubic(mp);
          const mx = pan * (84 + 130 * ease);
          const arcSign = m % 2 === 0 ? -1 : 1;
          const my = yLift + arcSign * (18 + 38 * Math.sin(mp * Math.PI)) - 14 * mp;
          const mAlpha =
            Math.sin(Math.min(1, mp / 0.22) * (Math.PI / 2)) * (1 - mp) * 0.85 * bootFadeOut;
          const mScale = 0.6 + 0.8 * Math.sin(mp * Math.PI);
          flowMotes[m].style.opacity = clamp01(mAlpha).toFixed(4);
          flowMotes[m].style.transform = `translate3d(${mx.toFixed(2)}px, ${my.toFixed(2)}px, 0) scale(${mScale.toFixed(3)})`;
        } else {
          flowMotes[m].style.opacity = "0";
        }
      }
    } else {
      flowPadGlow.style.opacity = "0";
      flowRingPrimary.style.opacity = "0";
      flowRingShimmer.style.opacity = "0";
      for (let m = 0; m < flowMotes.length; m += 1) {
        flowMotes[m].style.opacity = "0";
      }
    }

    if (bootOnlyMode) {
      const wt = Math.max(0, t - 1.0);
      const wIn = smoothstep(wt / 0.85);
      const wY = 86 - 12 * easeOutCubic(clamp01(wt / 0.95));
      const wAlpha = wIn * 0.9 * bootFadeOut;
      bootWordmarkText.style.opacity = clamp01(wAlpha).toFixed(4);
      bootWordmarkText.style.transform = `translate3d(0, ${wY.toFixed(2)}px, 0)`;
    } else {
      bootWordmarkText.style.opacity = "0";
    }
  }

  /**
   * Find the scene id for a <video> element.
   */
  function getVideoKey(vid) {
    for (const [key, el] of Object.entries(videos)) {
      if (el === vid) return key;
    }
    return null;
  }

  /**
   * Park a video cleanly at its configured start offset without triggering a play.
   */
  function parkVideoAtStart(key) {
    const vid = videos[key];
    const scene = sceneMap[key];
    if (!vid) return;
    const target = scene ? Number(scene.startOffsetSec) || 0 : 0;
    if (vid.readyState >= 1 && Math.abs(vid.currentTime - target) > 0.08) {
      try {
        vid.currentTime = target;
      } catch (_) {
        // Ignore if not yet seekable
      }
    }
  }

  /**
   * Sweep Settle Glint diagonal highlight across the frame without moving the video.
   */
  function triggerSceneOptics() {
    cinemaGlint.classList.remove("is-sweeping");
    void cinemaGlint.offsetWidth;
    cinemaGlint.classList.add("is-sweeping");
  }

  /**
   * Trigger brief optical impact or pre-sting whiteout surge.
   */
  function triggerImpactFlash(kind) {
    impactFlash.classList.remove("is-kick-flash", "is-finale-surge");
    void impactFlash.offsetWidth;
    impactFlash.classList.add(kind === "finale" ? "is-finale-surge" : "is-kick-flash");
  }

  /**
   * Crossfade smoothly between uncropped 1280x800 <video> elements at native 60fps cadence.
   */
  function crossfadeToVideo(nextKey) {
    const nextVid = videos[nextKey];
    const scene = sceneMap[nextKey];
    const prevVid = activeVideo;
    if (!nextVid) return;

    if (scene) {
      videoLayer.style.setProperty("--scene-ambient", buildAmbientGradient(scene.ambientStops));
      videoLayer.style.setProperty(
        "--scene-border",
        hexToRgbaCss(scene.borderColor || "#69cdff", 0.36)
      );
    }

    const startOffset = scene ? Number(scene.startOffsetSec) || 0 : 0;
    if (Math.abs(nextVid.currentTime - startOffset) > 0.08) {
      nextVid.currentTime = startOffset;
    }
    nextVid.playbackRate = playbackSpeed;
    videoLayer.dataset.scene = nextKey;

    nextVid.classList.add("is-top");
    nextVid.classList.add("is-visible");
    triggerSceneOptics();

    const p = nextVid.play();
    if (p && typeof p.catch === "function") {
      p.catch(() => {});
    }

    if (prevVid && prevVid !== nextVid) {
      const prevKey = getVideoKey(prevVid);
      prevVid.classList.remove("is-top");
      scheduleTimeout(() => {
        prevVid.classList.remove("is-visible");
        prevVid.pause();
        if (prevKey) {
          parkVideoAtStart(prevKey);
        }
      }, videoCrossfadeMs / playbackSpeed);
    }

    activeVideo = nextVid;
  }

  /**
   * Hide all active video layers (used on The Sting).
   */
  function hideAllVideos() {
    videoLayer.removeAttribute("data-scene");
    cinemaViewport.classList.remove("is-finale-buildup");
    Object.entries(videos).forEach(([key, vid]) => {
      vid.classList.remove("is-visible", "is-top");
      scheduleTimeout(() => {
        if (!vid.classList.contains("is-visible")) {
          vid.pause();
          parkVideoAtStart(key);
        }
      }, videoCrossfadeMs / playbackSpeed);
    });
    activeVideo = null;
  }

  /**
   * Flash large display typography in Lato Light uppercase (letter-spacing: 0.14em).
   */
  function flashTitle(copy) {
    titleText.classList.remove("is-flashing", "is-sting-title");
    titleText.textContent = copy;
    void titleText.offsetWidth;
    titleText.style.animationDuration = `${flashDurationMs / playbackSpeed}ms`;
    titleText.classList.add("is-flashing");
    scrimLayer.classList.add("is-visible");

    scheduleTimeout(() => {
      if (isRunning && !stingBackdrop.classList.contains("is-visible")) {
        scrimLayer.classList.remove("is-visible");
      }
    }, (flashDurationMs - Math.round(beatMs * 0.8)) / playbackSpeed);
  }

  /**
   * Fetch ./promo.config.json (or ?config=...) with graceful fallback to DEFAULT_CONFIG.
   */
  async function loadRuntimeConfig() {
    const params = new URLSearchParams(window.location.search);
    const configPath = params.get("config") || "./promo.config.json";
    if (window.location.protocol !== "file:" && typeof window.fetch === "function") {
      try {
        const resp = await window.fetch(configPath, { cache: "no-store" });
        if (resp.ok) {
          const parsed = await resp.json();
          return {
            ...DEFAULT_CONFIG,
            ...parsed,
            release: { ...DEFAULT_CONFIG.release, ...(parsed.release || {}) },
            timing: { ...DEFAULT_CONFIG.timing, ...(parsed.timing || {}) },
            audio: {
              ...DEFAULT_CONFIG.audio,
              ...(parsed.audio || {}),
              boot: { ...DEFAULT_CONFIG.audio.boot, ...((parsed.audio && parsed.audio.boot) || {}) },
              track: { ...DEFAULT_CONFIG.audio.track, ...((parsed.audio && parsed.audio.track) || {}) },
            },
            scenes:
              Array.isArray(parsed.scenes) && parsed.scenes.length > 0
                ? parsed.scenes
                : DEFAULT_CONFIG.scenes,
          };
        }
      } catch (_) {
        // Fallback to DEFAULT_CONFIG below
      }
    }
    return DEFAULT_CONFIG;
  }

  /**
   * Apply normalized config: populate <video>, <audio>, CSS vars, UI labels, and timeline cues.
   */
  function applyConfig(cfg) {
    activeConfig = cfg;

    const timing = cfg.timing;
    const release = cfg.release;
    bpm = Number(timing.bpm) || 135;
    beatMs = 60000 / bpm;
    videoCrossfadeMs = Number(timing.videoCrossfadeMs) || 320;
    const titleFlashBeats = Number(timing.titleFlashBeats) || 5.5;
    flashDurationMs = Math.round(beatMs * titleFlashBeats);

    const stingAtSec = Number(timing.stingAtSec) || 30.0;
    const finaleLeadBeats = Number(timing.finaleLeadBeats) || 2;
    stingAtMs = Math.round(stingAtSec * 1000);
    finaleBuildupMs = Math.round((stingAtSec - finaleLeadBeats * (60 / bpm)) * 1000);
    fadeOutStartMs = Math.round((Number(timing.trackFadeStartSec) || 33.5) * 1000);
    sequenceEndMs = Math.round((Number(timing.durationSec) || 36.0) * 1000);
    bootOnlyEndMs = Math.round((Number(timing.bootOnlyDurationSec) || 5.45) * 1000);

    bootFadeStartSec = Number(cfg.audio.boot.fadeStartSec ?? 3.7);
    bootEndSec = Number(cfg.audio.boot.endSec ?? 4.0);
    flowClicks = Array.isArray(cfg.audio.boot.flowClicks)
      ? cfg.audio.boot.flowClicks
      : DEFAULT_CONFIG.audio.boot.flowClicks;
    flowBloomStart = Number(cfg.audio.boot.bloomStartSec ?? 0.58);

    // Sync CSS custom timing variables
    const rootStyle = document.documentElement.style;
    rootStyle.setProperty("--beat", `${beatMs.toFixed(3)}ms`);
    rootStyle.setProperty("--half-beat", `${(beatMs * 0.5).toFixed(3)}ms`);
    rootStyle.setProperty("--bar", `${(beatMs * 4).toFixed(3)}ms`);

    // Update page & UI labels
    document.title = `${release.stingTitle} — Promo Sequence`;
    stage.setAttribute("aria-label", `${release.stingTitle} promo stage`);
    if (startEyebrow) {
      startEyebrow.textContent = `${release.stingTitle} \u00b7 ${bpm} BPM`;
    }
    if (bootWordmarkText) {
      bootWordmarkText.textContent = release.bootWordmark || release.name || "PYXIS";
    }
    if (optPromoMode) {
      optPromoMode.textContent = `Full Promo (${formatShortTime(sequenceEndMs / 1000)})`;
    }
    if (optBootMode) {
      optBootMode.textContent = `Boot Animation Only (${formatShortTime(bootOnlyEndMs / 1000)})`;
    }

    // Clear and populate <video> elements inside #cinemaViewport before #cinemaGlint
    Object.values(videos).forEach((el) => el.remove());
    for (const k of Object.keys(videos)) delete videos[k];
    for (const k of Object.keys(sceneMap)) delete sceneMap[k];

    const sortedScenes = [...cfg.scenes].sort((a, b) => a.startSec - b.startSec);
    sortedScenes.forEach((scene) => {
      const vid = document.createElement("video");
      vid.id = `vid_${scene.id}`;
      vid.className = "promo-video";
      vid.src = scene.webPath || scene.source;
      vid.preload = "auto";
      vid.muted = true;
      vid.playsInline = true;
      if (scene.loop) {
        vid.loop = true;
      }
      cinemaViewport.insertBefore(vid, cinemaGlint);
      videos[scene.id] = vid;
      sceneMap[scene.id] = scene;
    });

    // Clear and populate <audio> pool
    audioPool.innerHTML = "";
    for (const k of Object.keys(sfxAudio)) delete sfxAudio[k];

    const makeAudioEl = (id, src) => {
      const el = document.createElement("audio");
      el.id = id;
      el.src = src;
      el.preload = "auto";
      audioPool.appendChild(el);
      return el;
    };

    audio.boot = makeAudioEl("audioBoot", cfg.audio.boot.webPath || cfg.audio.boot.source);
    audio.track = makeAudioEl("audioTrack", cfg.audio.track.webPath || cfg.audio.track.source);
    (cfg.audio.sfx || []).forEach((sfx) => {
      sfxAudio[sfx.id] = makeAudioEl(`audioSfx_${sfx.id}`, sfx.webPath || sfx.source);
    });

    // Build declarative timeline from config scenes
    const firstScene = sortedScenes[0];
    kickCueId = `scene:${firstScene.id}`;

    const timeline = [
      {
        id: "drop",
        atMs: 0,
        label: "0:00 FLOW BOOT",
        run() {
          startFlowAudio(playbackSpeed);
          flowAura.classList.remove("is-exiting");
          remochiShapes.classList.remove("is-exiting", "is-sting");
          clearFlowInlineStyles();
          remochiShapes.classList.add("is-flow-live");
          renderFlowFrame(0, isBootOnly);
        },
      },
    ];

    const trackStartMs = Math.round(Number(cfg.audio.track.startSec ?? firstScene.startSec) * 1000);
    const firstSceneMs = Math.round(firstScene.startSec * 1000);
    if (trackStartMs < firstSceneMs) {
      timeline.push({
        id: "track-start",
        atMs: trackStartMs,
        label: `${formatShortTime(trackStartMs / 1000)} TRACK`,
        run() {
          stopFlowAudio();
          playAudio(audio.track, 1.0, playbackSpeed);
        },
      });
    }

    sortedScenes.forEach((scene, idx) => {
      const atMs = Math.round(scene.startSec * 1000);
      const isKickScene = idx === 0;

      timeline.push({
        id: `scene:${scene.id}`,
        atMs,
        label: `${formatShortTime(scene.startSec)} ${scene.label || scene.id.toUpperCase()}`,
        run() {
          if (isKickScene) {
            stopFlowAudio();
            if (trackStartMs >= firstSceneMs) {
              playAudio(audio.track, 1.0, playbackSpeed);
            }
            remochiShapes.classList.remove("is-flow-live");
            remochiShapes.classList.add("is-exiting");
            flowAura.classList.add("is-exiting");
            triggerImpactFlash("kick");
          }

          crossfadeToVideo(scene.id);

          if (scene.title) {
            flashTitle(scene.title);
          } else {
            scrimLayer.classList.remove("is-visible");
            titleText.classList.remove("is-flashing");
          }

          if (scene.buttonOverlay && scene.buttonOverlay.label) {
            overlayLabel.textContent = scene.buttonOverlay.label;
            systemdBtn.classList.remove("is-active");
            systemdPulse.classList.remove("is-pulsing");
            remochiOverlay.classList.remove("is-buildup");
            remochiOverlay.classList.add("is-visible");
          } else {
            remochiOverlay.classList.remove("is-visible", "is-buildup");
            systemdPulse.classList.remove("is-pulsing");
            systemdBtn.classList.remove("is-active");
          }
        },
      });

      if (scene.buttonOverlay && typeof scene.buttonOverlay.activeAtSec === "number") {
        const activeAtSec = scene.buttonOverlay.activeAtSec;
        const activeMs = Math.round(activeAtSec * 1000);
        const sfxEl = scene.buttonOverlay.sfxId ? sfxAudio[scene.buttonOverlay.sfxId] : null;
        timeline.push({
          id: `overlay-active:${scene.id}`,
          atMs: activeMs,
          label: `${formatShortTime(activeAtSec)} ${scene.buttonOverlay.label} ACTIVE`,
          run() {
            systemdBtn.classList.add("is-active");
            systemdPulse.classList.remove("is-pulsing");
            void systemdPulse.offsetWidth;
            systemdPulse.classList.add("is-pulsing");
            if (sfxEl) {
              playAudio(sfxEl, 1.0, playbackSpeed);
            }
          },
        });
      }
    });

    timeline.push({
      id: "finale-buildup",
      atMs: finaleBuildupMs,
      label: `${formatShortTime(finaleBuildupMs / 1000)} FINALE SURGE`,
      run() {
        cinemaViewport.classList.add("is-finale-buildup");
        if (remochiOverlay.classList.contains("is-visible")) {
          remochiOverlay.classList.add("is-buildup");
        }
        triggerImpactFlash("finale");
      },
    });

    timeline.push({
      id: "sting",
      atMs: stingAtMs,
      label: `${formatShortTime(stingAtSec)} THE STING`,
      run() {
        scrimLayer.classList.remove("is-visible");
        impactFlash.classList.remove("is-kick-flash", "is-finale-surge");
        remochiOverlay.classList.remove("is-visible", "is-buildup");
        systemdPulse.classList.remove("is-pulsing");
        hideAllVideos();
        stingBackdrop.classList.add("is-visible");

        clearFlowInlineStyles();
        remochiShapes.classList.remove("is-flow-live", "is-exiting");
        void remochiShapes.offsetWidth;
        remochiShapes.classList.add("is-sting");

        titleText.style.animationDuration = "";
        titleText.classList.remove("is-flashing");
        titleText.textContent = release.stingTitle || "PYXIS";
        void titleText.offsetWidth;
        titleText.classList.add("is-sting-title");
      },
    });

    timeline.push({
      id: "end",
      atMs: sequenceEndMs,
      label: `${formatShortTime(sequenceEndMs / 1000)} HOLD`,
      run() {
        if (audio.track) {
          audio.track.pause();
          audio.track.volume = 0;
        }
        isRunning = false;
        stage.classList.remove("is-playing");
      },
    });

    timeline.sort((a, b) => a.atMs - b.atMs);
    promoTimeline = timeline;

    bootTimeline = [
      timeline[0],
      {
        id: "boot-end",
        atMs: bootOnlyEndMs,
        label: `${formatShortTime(bootOnlyEndMs / 1000)} BOOT COMPLETE`,
        run() {
          stopFlowAudio();
          remochiShapes.classList.remove("is-flow-live");
          clearFlowInlineStyles();
          isRunning = false;
          stage.classList.remove("is-playing");
        },
      },
    ];
  }

  /**
   * Buffer all configured MP4 clips into in-memory Blob URLs and pre-park each clip's first frame.
   */
  function initPreloadMonitor() {
    const videoEntries = Object.entries(videos);
    const audioList = [audio.boot, audio.track, ...Object.values(sfxAudio)].filter(Boolean);
    const totalCount = videoEntries.length + audioList.length;
    const readySet = new Set();

    const updateStatus = () => {
      if (readySet.size >= totalCount) {
        preloadStatus.textContent = "All media buffered in memory — ready for 60fps capture.";
      } else {
        preloadStatus.textContent = `Buffering media into memory (${readySet.size}/${totalCount})…`;
      }
    };

    const markReady = (key) => {
      readySet.add(key);
      updateStatus();
    };

    audioList.forEach((a, idx) => {
      a.load();
      if (a.readyState >= 2) {
        markReady(`audio:${idx}`);
      } else {
        a.addEventListener("canplay", () => markReady(`audio:${idx}`), { once: true });
        a.addEventListener("loadeddata", () => markReady(`audio:${idx}`), { once: true });
      }
    });
    prefetchBootAudioBytes();

    const canFetchBlobs =
      window.location.protocol !== "file:" && typeof window.fetch === "function";

    videoEntries.forEach(([key, vid]) => {
      const origSrc = vid.getAttribute("src");
      const onMetadata = () => parkVideoAtStart(key);
      vid.addEventListener("loadedmetadata", onMetadata);

      if (canFetchBlobs && origSrc) {
        window
          .fetch(origSrc)
          .then((resp) => (resp.ok ? resp.blob() : null))
          .then((blob) => {
            if (!blob) {
              vid.load();
              return;
            }
            const blobUrl = URL.createObjectURL(blob);
            vid.src = blobUrl;
            vid.load();
          })
          .catch(() => {
            vid.load();
          });
      } else {
        vid.load();
      }

      if (vid.readyState >= 2) {
        parkVideoAtStart(key);
        markReady(`video:${key}`);
      } else {
        vid.addEventListener(
          "canplay",
          () => {
            parkVideoAtStart(key);
            markReady(`video:${key}`);
          },
          { once: true }
        );
      }
    });

    updateStatus();
  }

  function formatTimestamp(ms) {
    const clamped = Math.max(0, ms);
    const totalSec = Math.floor(clamped / 1000);
    const mins = String(Math.floor(totalSec / 60)).padStart(2, "0");
    const secs = String(totalSec % 60).padStart(2, "0");
    const millis = String(Math.floor(clamped % 1000)).padStart(3, "0");
    return `${mins}:${secs}.${millis}`;
  }

  function updateDebugHud(elapsedMs) {
    if (debugHud.hidden) return;
    const beat = (elapsedMs / beatMs).toFixed(1).padStart(4, "0");
    hudTime.textContent = formatTimestamp(elapsedMs);
    hudBeat.textContent =
      playbackSpeed === 1 ? `BEAT ${beat}` : `BEAT ${beat} (${playbackSpeed}×)`;
    hudCue.textContent = currentCueLabel;
  }

  /**
   * Read exact heard elapsed time in seconds during Flow intro.
   */
  function getFlowAudioSec(fallbackElapsedMs) {
    if (bootSource && audioCtx) {
      return Math.max(0, (audioCtx.currentTime - bootStartCtxTime) * playbackSpeed);
    }
    if (audio.boot && !audio.boot.paused && Number.isFinite(audio.boot.currentTime)) {
      return Math.max(0, audio.boot.currentTime - FLOW_MP3_PADDING_SEC);
    }
    return fallbackElapsedMs / 1000;
  }

  /**
   * Main requestAnimationFrame loop locked to audio sample clock and configured BPM grid.
   */
  function tick(now) {
    const activeSchedule = isBootOnly ? bootTimeline : promoTimeline;
    const rawElapsedMs = (now - startTime) * playbackSpeed;
    const inFlowPhase =
      firedCues.has("drop") &&
      !firedCues.has(kickCueId) &&
      !firedCues.has("track-start") &&
      !firedCues.has("boot-end");
    const flowSec = inFlowPhase ? getFlowAudioSec(rawElapsedMs) : rawElapsedMs / 1000;
    const elapsedMs = inFlowPhase ? Math.max(rawElapsedMs, flowSec * 1000) : rawElapsedMs;

    for (const cue of activeSchedule) {
      if (!firedCues.has(cue.id) && elapsedMs >= cue.atMs) {
        firedCues.add(cue.id);
        currentCueLabel = cue.label;
        cue.run();
      }
    }

    if (inFlowPhase) {
      renderFlowFrame(flowSec, isBootOnly);
      if (!isBootOnly && flowSec >= bootFadeStartSec && flowSec < bootEndSec) {
        const span = Math.max(0.05, bootEndSec - bootFadeStartSec);
        setFlowAudioVolume(1 - (flowSec - bootFadeStartSec) / span);
      }
    }

    if (
      !isBootOnly &&
      elapsedMs >= fadeOutStartMs &&
      elapsedMs < sequenceEndMs &&
      audio.track &&
      !audio.track.paused
    ) {
      const span = Math.max(100, sequenceEndMs - fadeOutStartMs);
      const progress = (elapsedMs - fadeOutStartMs) / span;
      audio.track.volume = Math.max(0, 1 - progress);
    }

    updateDebugHud(elapsedMs);

    if (isRunning) {
      rafId = window.requestAnimationFrame(tick);
    }
  }

  /**
   * Reset all media, CSS classes, and timeline state back to the Start overlay.
   */
  function resetSequence() {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    clearPendingTimers();
    stopFlowAudio();
    firedCues.clear();
    isRunning = false;
    isSettlingFullscreen = false;
    activeVideo = null;
    currentCueLabel = "READY";

    stage.classList.remove("is-playing");
    startOverlay.classList.remove("is-hidden");
    videoLayer.removeAttribute("data-scene");
    cinemaViewport.classList.remove("is-finale-buildup");
    cinemaGlint.classList.remove("is-sweeping");
    scrimLayer.classList.remove("is-visible");
    impactFlash.classList.remove("is-kick-flash", "is-finale-surge");
    stingBackdrop.classList.remove("is-visible");
    flowAura.classList.remove("is-exiting");
    remochiShapes.classList.remove("is-flow-live", "is-exiting", "is-sting");
    clearFlowInlineStyles();
    remochiOverlay.classList.remove("is-visible", "is-buildup");
    systemdPulse.classList.remove("is-pulsing");
    systemdBtn.classList.remove("is-active");

    titleText.style.animationDuration = "";
    titleText.classList.remove("is-flashing", "is-sting-title");
    titleText.textContent = "";

    Object.entries(videos).forEach(([key, vid]) => {
      vid.pause();
      vid.classList.remove("is-visible", "is-top");
      parkVideoAtStart(key);
    });

    [audio.boot, audio.track, ...Object.values(sfxAudio)].filter(Boolean).forEach((a) => {
      a.pause();
      a.currentTime = 0;
      a.volume = 1;
      a.playbackRate = 1;
    });

    updateDebugHud(0);
  }

  function toggleFullscreen(forceEnter = false) {
    if (!document.fullscreenElement) {
      const el = document.documentElement;
      if (el.requestFullscreen) {
        return el.requestFullscreen().catch(() => {});
      }
    } else if (!forceEnter && document.exitFullscreen) {
      return document.exitFullscreen().catch(() => {});
    }
    return Promise.resolve();
  }

  function cyclePlaybackSpeed() {
    if (!playbackSpeedSelect) return;
    const opts = Array.from(playbackSpeedSelect.options);
    const nextIdx = (playbackSpeedSelect.selectedIndex + 1) % opts.length;
    playbackSpeedSelect.selectedIndex = nextIdx;
  }

  /**
   * User gesture entry point: ensure config & audio decoded, settle fullscreen, start clock.
   */
  async function startPromo() {
    if (isRunning || isSettlingFullscreen) return;
    if (initPromise) {
      await initPromise;
    }

    isSettlingFullscreen = true;
    isBootOnly = sequenceModeSelect ? sequenceModeSelect.value === "boot" : false;
    playbackSpeed = Number.parseFloat(playbackSpeedSelect ? playbackSpeedSelect.value : "1") || 1;
    startOverlay.classList.add("is-hidden");
    stage.classList.add("is-playing");

    const needsFs = autoFullscreen.checked && !document.fullscreenElement;
    if (needsFs) {
      toggleFullscreen(true);
    }

    await ensureAudioReady();

    const launchClock = () => {
      if (!isSettlingFullscreen) return;
      isSettlingFullscreen = false;
      clearPendingTimers();
      firedCues.clear();
      isRunning = true;
      startTime = performance.now();
      tick(startTime);
    };

    if (needsFs) {
      scheduleTimeout(launchClock, FULLSCREEN_SETTLE_MS);
    } else {
      launchClock();
    }
  }

  startBtn.addEventListener("click", startPromo);

  window.addEventListener("keydown", (e) => {
    if (e.target && e.target.tagName === "INPUT") return;

    const key = e.key.toLowerCase();
    if (key === "f") {
      e.preventDefault();
      toggleFullscreen(false);
    } else if (key === "s" && !startOverlay.classList.contains("is-hidden")) {
      e.preventDefault();
      cyclePlaybackSpeed();
    } else if (key === "r") {
      e.preventDefault();
      resetSequence();
    } else if (key === "d") {
      e.preventDefault();
      debugHud.hidden = !debugHud.hidden;
      if (!debugHud.hidden) {
        updateDebugHud(isRunning ? (performance.now() - startTime) * playbackSpeed : 0);
      }
    } else if ((e.key === " " || e.key === "Enter") && !startOverlay.classList.contains("is-hidden")) {
      e.preventDefault();
      startPromo();
    }
  });

  initPromise = loadRuntimeConfig().then((cfg) => {
    applyConfig(cfg);
    initPreloadMonitor();
  });
})();
