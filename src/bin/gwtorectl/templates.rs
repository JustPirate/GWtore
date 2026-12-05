#[derive(Clone, Copy)]
pub enum StarterTemplate {
    Canvas,
    Dom,
    WebGl,
}

impl StarterTemplate {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "canvas" => Ok(Self::Canvas),
            "dom" => Ok(Self::Dom),
            "webgl" => Ok(Self::WebGl),
            _ => Err(format!(
                "unknown template '{value}'; choose canvas, dom, or webgl"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Canvas => "canvas",
            Self::Dom => "dom",
            Self::WebGl => "webgl",
        }
    }
}

pub struct TemplateAssets {
    pub renderer: &'static str,
    pub html: &'static [u8],
    pub css: &'static [u8],
    pub javascript: &'static [u8],
}

pub fn assets(template: StarterTemplate) -> TemplateAssets {
    match template {
        StarterTemplate::Canvas => TemplateAssets {
            renderer: "canvas2d",
            html: br#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>My gwtore wallpaper</title>
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <canvas id="game" aria-label="Wallpaper game"></canvas>
  <button id="play" type="button">Play</button>
  <script src="game.js"></script>
</body>
</html>
"#,
            css: br#"* { box-sizing: border-box; }
html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; }
body { background: #102747; color: #fff; font: 600 14px system-ui, sans-serif; }
canvas { display: block; width: 100%; height: 100%; }
#play { position: fixed; left: 24px; bottom: 20px; padding: 9px 16px; border: 0; border-radius: 999px; background: #f4c95d; color: #172d3a; font: inherit; }
"#,
            javascript: br##"(() => {
  const canvas = document.querySelector("#game");
  const ctx = canvas.getContext("2d");
  let width = 1, height = 1;
  function resize() {
    const scale = Math.min(devicePixelRatio || 1, 1.5);
    width = canvas.clientWidth; height = canvas.clientHeight;
    canvas.width = Math.round(width * scale); canvas.height = Math.round(height * scale);
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
  }
  addEventListener("resize", resize); resize();
  function frame() {
    const sky = ctx.createLinearGradient(0, 0, 0, height);
    sky.addColorStop(0, "#163a67"); sky.addColorStop(1, "#6bbbd0");
    ctx.fillStyle = sky; ctx.fillRect(0, 0, width, height);
    ctx.fillStyle = "#fff0be";
    ctx.beginPath(); ctx.arc(width * 0.78, height * 0.22, 34, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = "#fff"; ctx.font = "600 20px system-ui"; ctx.textAlign = "center";
    ctx.fillText("Your HTML game is running on gwtore", width / 2, height / 2);
  }
  let timer = 0;
  function schedule() {
    if (document.hidden || timer) return;
    timer = setTimeout(() => {
      timer = 0;
      requestAnimationFrame(() => { frame(); schedule(); });
    }, 108);
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && timer) { clearTimeout(timer); timer = 0; }
    else schedule();
  });
  schedule();
  const playButton = document.querySelector("#play");
  playButton.addEventListener("click", () => window.Wallpaper.requestPlay());
  window.Wallpaper.registerPlayTarget(playButton);
  window.Wallpaper.onStateChange((state) => document.body.dataset.state = state);
})();
"##,
        },
        StarterTemplate::Dom => TemplateAssets {
            renderer: "dom",
            html: br#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Twilight Match</title>
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <main class="scene">
    <header><p class="eyebrow">GWTore &#183; DOM starter</p><h1>Twilight Match</h1><p id="status">A quiet memory game for your desktop</p></header>
    <section id="cards" class="cards" aria-label="Memory cards"></section>
    <p id="score" class="score">Choose Play to begin</p>
  </main>
  <button id="play" type="button">Play</button>
  <script src="game.js"></script>
</body>
</html>
"#,
            css: br#"* { box-sizing: border-box; }
html, body { width: 100%; height: 100%; margin: 0; overflow: hidden; }
body { color: #f8f3df; background: radial-gradient(ellipse at 50% 110%, #365d76 0, #182b4b 48%, #0d1730 100%); font: 500 16px system-ui, sans-serif; }
.scene { width: min(680px, 92vw); margin: 8vh auto 0; text-align: center; }
header { text-shadow: 0 2px 20px #081329; }
.eyebrow { color: #b7d2dc; letter-spacing: .16em; text-transform: uppercase; font-size: 12px; }
h1 { margin: 8px 0; font-size: clamp(30px, 5vw, 54px); font-weight: 600; }
#status, .score { color: #d1dce3; }
.cards { display: grid; grid-template-columns: repeat(4, minmax(56px, 112px)); justify-content: center; gap: 12px; margin: 34px auto 16px; }
.card { aspect-ratio: 1; border: 1px solid #d7e4de66; border-radius: 18px; color: #f8f3df; background: linear-gradient(145deg, #6f8f9b, #304b68); font: 600 clamp(24px, 5vw, 42px) system-ui; box-shadow: 0 8px 24px #08132977; cursor: pointer; }
.card.open, .card.matched { background: linear-gradient(145deg, #efcb79, #d78d65); color: #26364a; }
.card.matched { opacity: .68; }
#play { position: fixed; left: 24px; bottom: 20px; padding: 10px 18px; border: 0; border-radius: 999px; background: #f4c95d; color: #172d3a; font: 600 14px system-ui; cursor: pointer; }
"#,
            javascript: br##"(() => {
  const symbols = ["\u2726", "\u263e", "\u2727", "\u274b"];
  const cardsNode = document.querySelector("#cards");
  const statusNode = document.querySelector("#status");
  const scoreNode = document.querySelector("#score");
  const playButton = document.querySelector("#play");
  let active = false, first = null, lock = false, matches = 0, turns = 0;
  function buildBoard() {
    cardsNode.replaceChildren();
    first = null; lock = false; matches = 0; turns = 0;
    const deck = [...symbols, ...symbols].sort(() => Math.random() - 0.5);
    deck.forEach((symbol) => {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "card";
      card.setAttribute("aria-label", "Hidden card");
      card.addEventListener("click", () => reveal(card, symbol));
      cardsNode.append(card);
    });
    statusNode.textContent = "Find the four matching pairs";
    scoreNode.textContent = "Turns: 0";
  }
  function reveal(card, symbol) {
    if (!active || lock || card.classList.contains("open") || card.classList.contains("matched")) return;
    card.textContent = symbol;
    card.setAttribute("aria-label", symbol);
    card.classList.add("open");
    if (!first) { first = card; return; }
    turns++;
    scoreNode.textContent = "Turns: " + turns;
    if (first.textContent === card.textContent) {
      first.classList.replace("open", "matched");
      card.classList.replace("open", "matched");
      first = null; matches++;
      if (matches === symbols.length) {
        statusNode.textContent = "All pairs found";
        scoreNode.textContent = "Finished in " + turns + " turns";
      }
      return;
    }
    const previous = first;
    first = null; lock = true;
    setTimeout(() => {
      previous.textContent = ""; card.textContent = "";
      previous.setAttribute("aria-label", "Hidden card");
      card.setAttribute("aria-label", "Hidden card");
      previous.classList.remove("open"); card.classList.remove("open");
      lock = false;
    }, 700);
  }
  playButton.addEventListener("click", () => window.Wallpaper.requestPlay());
  window.Wallpaper.registerPlayTarget(playButton);
  window.Wallpaper.onStateChange((state) => {
    document.body.dataset.state = state;
    if (state === "playing" && !active) { active = true; buildBoard(); }
    if (state === "ambient" || state === "paused") active = false;
  });
  addEventListener("keydown", (event) => {
    if (event.code === "Escape") window.Wallpaper.returnToAmbient();
  });
})();
"##,
        },
        StarterTemplate::WebGl => TemplateAssets {
            renderer: "webgl",
            html: br#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>WebGL Twilight</title>
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <canvas id="scene" aria-label="Animated WebGL wallpaper"></canvas>
  <p id="message" role="status"></p>
  <button id="play" type="button">Play</button>
  <script src="game.js"></script>
</body>
</html>
"#,
            css: br#"* { box-sizing: border-box; }
html, body, canvas { width: 100%; height: 100%; margin: 0; overflow: hidden; }
body { background: #122440; color: #fff; font: 500 14px system-ui, sans-serif; }
canvas { display: block; }
#message { position: fixed; left: 50%; top: 50%; transform: translate(-50%, -50%); }
#play { position: fixed; left: 24px; bottom: 20px; padding: 10px 18px; border: 0; border-radius: 999px; background: #f4c95d; color: #172d3a; font: 600 14px system-ui; cursor: pointer; }
"#,
            javascript: br##"(() => {
  const canvas = document.querySelector("#scene");
  const message = document.querySelector("#message");
  const gl = canvas.getContext("webgl", { alpha: false, antialias: false, powerPreference: "low-power" });
  const playButton = document.querySelector("#play");
  playButton.addEventListener("click", () => window.Wallpaper.requestPlay());
  window.Wallpaper.registerPlayTarget(playButton);
  if (!gl) { message.textContent = "WebGL is unavailable in this browser"; return; }
  const vertex = "attribute vec2 position;\nvarying vec2 uv;\nvoid main() { uv = position * 0.5 + 0.5; gl_Position = vec4(position, 0.0, 1.0); }";
  const fragment = "precision mediump float;\nuniform float time;\nvarying vec2 uv;\nvoid main() {\n  float wave = 0.5 + 0.5 * sin(uv.x * 5.0 + uv.y * 3.0 + time * 0.35);\n  vec3 night = vec3(0.035, 0.075, 0.16);\n  vec3 dusk = vec3(0.31, 0.49, 0.62);\n  vec3 glow = vec3(0.94, 0.68, 0.43);\n  float horizon = smoothstep(0.05, 0.95, uv.y);\n  gl_FragColor = vec4(mix(mix(night, dusk, horizon), glow, wave * 0.12 * horizon), 1.0);\n}";
  function compile(type, source) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source); gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
    return shader;
  }
  try {
    const program = gl.createProgram();
    gl.attachShader(program, compile(gl.VERTEX_SHADER, vertex));
    gl.attachShader(program, compile(gl.FRAGMENT_SHADER, fragment));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
    gl.useProgram(program);
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 1,-1, -1,1, -1,1, 1,-1, 1,1]), gl.STATIC_DRAW);
    const position = gl.getAttribLocation(program, "position");
    gl.enableVertexAttribArray(position); gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
    const time = gl.getUniformLocation(program, "time");
    let fps = 8, timer = 0, frameId = 0;
    function resize() {
      const scale = Math.min(devicePixelRatio || 1, 1.5);
      canvas.width = Math.max(1, Math.round(canvas.clientWidth * scale));
      canvas.height = Math.max(1, Math.round(canvas.clientHeight * scale));
      gl.viewport(0, 0, canvas.width, canvas.height);
    }
    function frame() {
      frameId = 0;
      if (document.hidden) return;
      gl.uniform1f(time, performance.now() * 0.001);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
      schedule();
    }
    function schedule() {
      if (document.hidden || timer || frameId) return;
      timer = setTimeout(() => {
        timer = 0;
        frameId = requestAnimationFrame(frame);
      }, 1000 / fps);
    }
    function stop() {
      if (timer) { clearTimeout(timer); timer = 0; }
      if (frameId) { cancelAnimationFrame(frameId); frameId = 0; }
    }
    addEventListener("resize", resize); resize();
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) stop();
      else schedule();
    });
    window.Wallpaper.onStateChange((state) => {
      document.body.dataset.state = state;
      fps = state === "playing" ? 30 : 8;
      stop();
      schedule();
    });
    schedule();
  } catch (error) {
    message.textContent = "WebGL setup failed: " + String(error);
  }
})();
"##,
        },
    }
}
