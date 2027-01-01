import init, { WasmGameBoy, WebButton } from "./pkg/gb_web.js";

const WIDTH = 160;
const HEIGHT = 144;
const CPU_CLOCK_HZ = 4_194_304;
const FRAME_M_CYCLES = 17_556;
const M_CYCLE_CLOCK = 4;
const FRAME_DURATION_MS = 1000 / (CPU_CLOCK_HZ / (FRAME_M_CYCLES * M_CYCLE_CLOCK));
const MAX_ACCUMULATED_MS = 250;
const MAX_AUDIO_BUFFER_SECONDS = 0.25;

const romInput = document.querySelector("#rom");
const startButton = document.querySelector("#start");
const stopButton = document.querySelector("#stop");
const volumeInput = document.querySelector("#volume");
const status = document.querySelector("#status");
const canvas = document.querySelector("#screen");
const touchControls = document.querySelector(".touch-controls");
const ctx = canvas.getContext("2d");
ctx.imageSmoothingEnabled = false;

let emulator = null;
let audio = null;
let animationHandle = null;
let saveKey = null;
let currentSessionId = null;
let lastFrameTime = null;
let accumulatedTime = 0;
const activePointers = new Map();

class AudioHandle {
  constructor() {
    const AudioContext = window.AudioContext || window.webkitAudioContext;
    this.context = new AudioContext({ sampleRate: 48_000 });
    this.gain = this.context.createGain();
    this.gain.connect(this.context.destination);
    this.nextStartTime = this.context.currentTime;
  }

  append(samples) {
    const frameCount = samples.length / 2;
    const buffer = this.context.createBuffer(2, frameCount, 48_000);
    const left = buffer.getChannelData(0);
    const right = buffer.getChannelData(1);

    for (let i = 0; i < frameCount; i += 1) {
      left[i] = samples[i * 2];
      right[i] = samples[i * 2 + 1];
    }

    const source = this.context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.gain);

    const startTime = Math.max(this.context.currentTime, this.nextStartTime);
    source.start(startTime);
    this.nextStartTime = startTime + buffer.duration;
  }

  length() {
    return Math.max(0, this.nextStartTime - this.context.currentTime);
  }

  async play() {
    if (this.context.state !== "running") {
      await this.context.resume();
    }
  }

  async pause() {
    if (this.context.state === "running") {
      await this.context.suspend();
    }
  }

  set_volume(volume) {
    this.gain.gain.value = volume;
  }

  stop() {
    this.context.close();
  }
}

function currentVolume() {
  return Number(volumeInput.value) / 100;
}

const keyMap = new Map([
  ["ArrowUp", WebButton.Up],
  ["ArrowDown", WebButton.Down],
  ["ArrowLeft", WebButton.Left],
  ["ArrowRight", WebButton.Right],
  ["1", WebButton.Select],
  ["2", WebButton.Start],
  ["Shift", WebButton.Select],
  ["Enter", WebButton.Start],
  ["z", WebButton.A],
  ["Z", WebButton.A],
  ["x", WebButton.B],
  ["X", WebButton.B],
]);

const touchButtonMap = new Map([
  ["Up", WebButton.Up],
  ["Down", WebButton.Down],
  ["Left", WebButton.Left],
  ["Right", WebButton.Right],
  ["Select", WebButton.Select],
  ["Start", WebButton.Start],
  ["A", WebButton.A],
  ["B", WebButton.B],
]);

function readFile(file) {
  return file.arrayBuffer().then((buffer) => new Uint8Array(buffer));
}

function drawFrame() {
  const frame = emulator.frame_buffer();
  const image = new ImageData(new Uint8ClampedArray(frame), WIDTH, HEIGHT);
  ctx.putImageData(image, 0, 0);
}

function bytesToBase64(bytes) {
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const chunk = bytes.subarray(i, i + chunkSize);
    binary += String.fromCharCode(...chunk);
  }
  return btoa(binary);
}

function flushSave() {
  if (!emulator) {
    return;
  }
  const save = emulator.take_save_data();
  if (save.length > 0 && saveKey !== null) {
    localStorage.setItem(saveKey, bytesToBase64(save));
  }
}

function loadSave(key) {
  const encoded = localStorage.getItem(key);
  if (!encoded) {
    return undefined;
  }
  const binary = atob(encoded);
  return Uint8Array.from(binary, (char) => char.charCodeAt(0));
}

function stopLoop() {
  if (animationHandle !== null) {
    cancelAnimationFrame(animationHandle);
    animationHandle = null;
  }
  lastFrameTime = null;
  accumulatedTime = 0;
}

function startLoop() {
  stopLoop();
  animationHandle = requestAnimationFrame(tick);
}

function sessionIdFor(romFile) {
  return [
    romFile.name,
    romFile.size,
    romFile.lastModified,
  ].join(":");
}

function disposeSession() {
  releaseAllTouchButtons();
  flushSave();
  stopLoop();
  if (audio) {
    audio.stop();
  }
  emulator = null;
  audio = null;
  saveKey = null;
  currentSessionId = null;
}

function releaseTouchButton(pointerId) {
  const entry = activePointers.get(pointerId);
  if (!entry) {
    return;
  }
  if (emulator) {
    emulator.button_up(entry.button);
  }
  entry.element.classList.remove("is-pressed");
  activePointers.delete(pointerId);
}

function releaseAllTouchButtons() {
  for (const pointerId of [...activePointers.keys()]) {
    releaseTouchButton(pointerId);
  }
}

touchControls.addEventListener("pointerdown", (event) => {
  const element = event.target.closest("[data-button]");
  if (!element || !emulator) {
    return;
  }
  event.preventDefault();
  const button = touchButtonMap.get(element.dataset.button);
  activePointers.set(event.pointerId, { button, element });
  element.classList.add("is-pressed");
  emulator.button_down(button);
  element.setPointerCapture(event.pointerId);
});

for (const eventName of ["pointerup", "pointercancel", "lostpointercapture"]) {
  touchControls.addEventListener(eventName, (event) => {
    event.preventDefault();
    releaseTouchButton(event.pointerId);
  });
}

function tick(timestamp) {
  if (!emulator) {
    return;
  }

  if (lastFrameTime === null) {
    lastFrameTime = timestamp;
    animationHandle = requestAnimationFrame(tick);
    return;
  }

  const elapsed = Math.min(timestamp - lastFrameTime, MAX_ACCUMULATED_MS);
  lastFrameTime = timestamp;
  accumulatedTime += elapsed;

  let frameRan = false;
  while (accumulatedTime >= FRAME_DURATION_MS) {
    if (audio && audio.length() >= MAX_AUDIO_BUFFER_SECONDS) {
      break;
    }

    emulator.run_frame();
    accumulatedTime -= FRAME_DURATION_MS;
    frameRan = true;
  }

  if (frameRan) {
    drawFrame();
    flushSave();
  }

  animationHandle = requestAnimationFrame(tick);
}

function setStatus(message) {
  status.textContent = message;
}

window.addEventListener("keydown", (event) => {
  if (!emulator) {
    return;
  }
  const button = keyMap.get(event.key);
  if (button === undefined) {
    return;
  }
  event.preventDefault();
  emulator.button_down(button);
});

window.addEventListener("keyup", (event) => {
  if (!emulator) {
    return;
  }
  const button = keyMap.get(event.key);
  if (button === undefined) {
    return;
  }
  event.preventDefault();
  emulator.button_up(button);
});

stopButton.addEventListener("click", () => {
  releaseAllTouchButtons();
  flushSave();
  stopLoop();
  if (audio) {
    audio.pause();
  }
  stopButton.disabled = true;
  setStatus("Paused.");
});

window.addEventListener("blur", releaseAllTouchButtons);

volumeInput.addEventListener("input", () => {
  if (audio) {
    audio.set_volume(currentVolume());
  }
});

startButton.addEventListener("click", async () => {
  const romFile = romInput.files?.[0];
  if (!romFile) {
    setStatus("Cartridge ROM が必要です。");
    return;
  }

  const nextSessionId = sessionIdFor(romFile);

  if (emulator && currentSessionId === nextSessionId) {
    if (animationHandle !== null) {
      setStatus(`Already running ${emulator.title()}`);
      return;
    }
    if (audio) {
      await audio.play();
    }
    stopButton.disabled = false;
    setStatus(`Resumed ${emulator.title()}`);
    startLoop();
    return;
  }

  startButton.disabled = true;
  setStatus("Loading wasm...");

  try {
    await init();
    const [rom] = await Promise.all([readFile(romFile)]);
    disposeSession();
    saveKey = `gb-save:${romFile.name}`;
    const save = loadSave(saveKey);
    emulator = new WasmGameBoy(rom, save);
    audio = new AudioHandle();
    await audio.play();
    audio.set_volume(currentVolume());
    emulator.set_audio_callback((buffer) => audio.append(buffer));
    currentSessionId = nextSessionId;
    drawFrame();
    stopButton.disabled = false;
    setStatus(`Running ${emulator.title()}`);
    startLoop();
  } catch (error) {
    console.error(error);
    setStatus(`Failed: ${error}`);
    disposeSession();
  } finally {
    startButton.disabled = false;
  }
});
