(() => {
  const canvas = document.querySelector("#game");
  const ctx = canvas.getContext("2d", { alpha: false });
  const hint = document.querySelector("#hint");
  const playButton = document.querySelector("#play");
  const state = { mode: "ambient", birdY: 0.45, velocity: 0, pipes: [], score: 0, highScore: 0, last: 0, elapsed: 0 };
  const stars = Array.from({ length: 70 }, (_, i) => ({ x: (i * 7919 % 1000) / 1000, y: (i * 3571 % 850) / 1000, r: (i % 3) + 1 }));
  let width = 1, height = 1, scale = 1;
  let sky, moon;
  let frameTimer = 0, animationFrame = 0;

  function resize() {
    // A 1.5x backing store keeps high-DPI canvas memory well below 2x scaling.
    scale = Math.min(devicePixelRatio || 1, 1.5);
    width = canvas.clientWidth;
    height = canvas.clientHeight;
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    sky = ctx.createLinearGradient(0, 0, 0, height);
    sky.addColorStop(0, "#163a67"); sky.addColorStop(1, "#6bbbd0");
    moon = ctx.createRadialGradient(width * 0.78, height * 0.22, 3, width * 0.78, height * 0.22, height * 0.14);
    moon.addColorStop(0, "#fff4c6"); moon.addColorStop(0.12, "#fff4c6cc"); moon.addColorStop(1, "#fff4c600");
  }
  resize();

  function start() {
    state.mode = "playing";
    state.birdY = 0.45;
    state.velocity = 0;
    state.pipes = [];
    state.score = 0;
    state.elapsed = 0;
    document.body.classList.remove("ready", "paused", "game-over");
    document.body.classList.add("playing");
  }
  function flap() {
    if (state.mode === "ambient") start();
    if (state.mode === "playing") state.velocity = -0.52;
    else if (state.mode === "game_over") window.Wallpaper.requestPlay();
  }
  function gameOver() {
    if (state.mode !== "playing") return;
    state.mode = "game_over";
    document.body.classList.remove("playing");
    if (state.score > state.highScore) {
      state.highScore = state.score;
      window.Wallpaper.storage.set("highScore", state.highScore).catch(() => {});
    }
    window.Wallpaper.reportGameOver({ score: state.score, highScore: state.highScore });
  }

  addEventListener("keydown", (event) => {
    if (event.code === "Space" || event.code === "ArrowUp") { event.preventDefault(); flap(); }
    if (event.code === "Escape") window.Wallpaper.returnToAmbient();
  });
  canvas.addEventListener("pointerdown", flap);
  playButton.addEventListener("pointerenter", () => {
    if (state.mode === "ambient") document.body.classList.add("ready");
  });
  playButton.addEventListener("pointerleave", () => {
    document.body.classList.remove("ready");
  });
  playButton.addEventListener("click", (event) => {
    event.preventDefault();
    state.mode = "starting";
    window.Wallpaper.requestPlay();
  });
  window.Wallpaper.onStateChange((next) => {
    if (next === "playing") { if (state.mode !== "playing") start(); }
    else if (next === "ready") {
      state.mode = "ready";
      document.body.classList.add("ready");
    }
    else if (next === "ambient") {
      state.mode = "ambient";
      state.pipes = [];
      document.body.classList.remove("playing");
      document.body.classList.remove("game-over");
      document.body.classList.remove("ready", "paused");
    } else if (next === "paused") {
      state.mode = "paused";
      document.body.classList.remove("playing", "ready");
      document.body.classList.add("paused");
    } else if (next === "game_over") {
      state.mode = "game_over";
      document.body.classList.remove("playing");
      document.body.classList.add("game-over");
    }
  });

  function drawBird(y, t) {
    const x = width * 0.32;
    const cy = y * height;
    ctx.save();
    ctx.translate(x, cy);
    ctx.rotate(state.mode === "playing" ? Math.max(-0.35, Math.min(0.7, state.velocity)) : Math.sin(t * 1.7) * 0.05);
    ctx.fillStyle = "#ffd166";
    ctx.beginPath(); ctx.ellipse(0, 0, 22, 17, 0, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = "#fff";
    ctx.beginPath(); ctx.arc(9, -6, 6, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = "#17334b";
    ctx.beginPath(); ctx.arc(11, -6, 2.4, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = "#ff7b54";
    ctx.beginPath(); ctx.moveTo(17, 1); ctx.lineTo(33, 5); ctx.lineTo(17, 9); ctx.fill();
    ctx.restore();
  }

  function scheduleFrame() {
    if (document.hidden || frameTimer || animationFrame) return;
    const fps = state.mode === "playing" ? 30 : 8;
    // Allow one display refresh after the timer; this gives an approximate cap
    // without keeping a requestAnimationFrame callback running at 60 Hz.
    const delay = Math.max(0, 1000 / fps - 17);
    frameTimer = setTimeout(() => {
      frameTimer = 0;
      animationFrame = requestAnimationFrame((now) => {
        animationFrame = 0;
        frame(now);
      });
    }, delay);
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      if (frameTimer) clearTimeout(frameTimer);
      if (animationFrame) cancelAnimationFrame(animationFrame);
      frameTimer = 0;
      animationFrame = 0;
      state.last = 0;
    } else {
      state.last = 0;
      scheduleFrame();
    }
  });

  addEventListener("resize", () => {
    resize();
    scheduleFrame();
  });

  window.Wallpaper.storage.get("highScore").then((value) => {
    if (Number.isFinite(value)) state.highScore = value;
  }).catch(() => {});

  function frame(now) {
    const dt = Math.min((now - (state.last || now)) / 1000, 0.04);
    state.last = now;
    state.elapsed += dt;
    const t = now / 1000;
    ctx.fillStyle = sky; ctx.fillRect(0, 0, width, height);
    ctx.globalAlpha = 0.58;
    for (const star of stars) {
      ctx.fillStyle = "#e8fbff";
      ctx.beginPath(); ctx.arc(star.x * width, star.y * height * 0.72, star.r * 0.55, 0, Math.PI * 2); ctx.fill();
    }
    ctx.globalAlpha = 1;
    ctx.fillStyle = moon; ctx.fillRect(width * 0.62, height * 0.06, width * 0.32, height * 0.32);
    ctx.fillStyle = "#fff0be"; ctx.beginPath(); ctx.arc(width * 0.78, height * 0.22, Math.min(width, height) * 0.035, 0, Math.PI * 2); ctx.fill();

    let birdY = 0.45 + Math.sin(t * 0.8) * 0.035;
    if (state.mode === "playing") {
      state.velocity += 1.35 * dt;
      state.birdY += state.velocity * dt;
      birdY = state.birdY;
      if (state.elapsed > 1 && (state.pipes.length === 0 || state.pipes.at(-1).x < width - 280)) {
        const gap = Math.max(150, height * 0.3);
        state.pipes.push({ x: width + 30, gapY: height * (0.27 + Math.random() * 0.42), gap, scored: false });
      }
      for (const pipe of state.pipes) {
        pipe.x -= width * 0.34 * dt;
        const pipeWidth = Math.max(58, width * 0.055);
        const top = pipe.gapY - pipe.gap / 2;
        const bottom = pipe.gapY + pipe.gap / 2;
        ctx.fillStyle = "#286d62";
        ctx.fillRect(pipe.x, 0, pipeWidth, top);
        ctx.fillRect(pipe.x, bottom, pipeWidth, height - bottom);
        ctx.fillStyle = "#3f9b79";
        ctx.fillRect(pipe.x - 7, top - 18, pipeWidth + 14, 18);
        ctx.fillRect(pipe.x - 7, bottom, pipeWidth + 14, 18);
        const bx = width * 0.32;
        if (bx + 17 > pipe.x && bx - 17 < pipe.x + pipeWidth && (birdY * height - 13 < top || birdY * height + 13 > bottom)) gameOver();
        if (!pipe.scored && pipe.x + pipeWidth < bx) { pipe.scored = true; state.score += 1; }
      }
      state.pipes = state.pipes.filter(pipe => pipe.x > -100);
      if (birdY < 0.03 || birdY > 0.92) gameOver();
      ctx.fillStyle = "#fff"; ctx.font = "700 28px system-ui"; ctx.textAlign = "center";
      ctx.fillText(String(state.score), width / 2, 54);
    }
    drawBird(birdY, t);
    ctx.fillStyle = "#244d52";
    ctx.beginPath(); ctx.moveTo(0, height * 0.88); ctx.quadraticCurveTo(width * 0.25, height * 0.78, width * 0.5, height * 0.88); ctx.quadraticCurveTo(width * 0.76, height * 0.94, width, height * 0.82); ctx.lineTo(width, height); ctx.lineTo(0, height); ctx.fill();
    if (state.mode === "game_over") {
      ctx.fillStyle = "#09243acc"; ctx.fillRect(0, 0, width, height);
      ctx.fillStyle = "#fff"; ctx.font = "700 34px system-ui"; ctx.textAlign = "center";
      ctx.fillText("Flight over", width / 2, height / 2 - 8);
      ctx.font = "500 16px system-ui"; ctx.fillText(`Score ${state.score} · Best ${state.highScore} · Press Space to retry`, width / 2, height / 2 + 26);
    }
    scheduleFrame();
  }
  scheduleFrame();
})();
