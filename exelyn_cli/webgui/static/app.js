/* EXELYN AGENT — local web GUI (vanilla JS, no build step). */
(() => {
  "use strict";

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

  const token = new URLSearchParams(location.search).get("token") || sessionStorage.getItem("exelyn-token") || "";
  if (token) sessionStorage.setItem("exelyn-token", token);

  const state = {
    view: "chat",
    sessionId: null,
    sessions: [],
    settings: {},
    providers: [],
    portals: [],
    activePortal: "",
    cwd: "",
    busy: false,
    filesPath: ".",
    filesParent: ".",
    swarmRoles: [],
    swarmSprites: null,
    swarm: null,
    swarmSelected: "",
    swarmSource: null,
    swarmRenderQueued: false,
  };

  // ------------------------------------------------------------------ utils
  const esc = (s) =>
    String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

  function toast(message, bad = false) {
    const el = $("#toast");
    el.textContent = message;
    el.classList.toggle("bad", bad);
    el.classList.add("show");
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.remove("show"), 2600);
  }

  async function api(path, options = {}) {
    const headers = { "Content-Type": "application/json", ...(options.headers || {}) };
    if (token) headers["X-Exelyn-Token"] = token;
    const res = await fetch(path, { ...options, headers });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.ok === false) throw new Error(data.error || `HTTP ${res.status}`);
    return data;
  }

  function md(text) {
    const blocks = [];
    let src = String(text ?? "").replace(/\r\n/g, "\n");
    src = src.replace(/```([\w+-]*)\n?([\s\S]*?)```/g, (_, lang, code) => {
      blocks.push(`<pre><code data-lang="${esc(lang)}">${esc(code.replace(/\n$/, ""))}</code></pre>`);
      return `\u0000BLOCK${blocks.length - 1}\u0000`;
    });
    src = esc(src);
    src = src
      .replace(/^### (.+)$/gm, "<h3>$1</h3>")
      .replace(/^## (.+)$/gm, "<h2>$1</h2>")
      .replace(/^# (.+)$/gm, "<h1>$1</h1>")
      .replace(/^&gt; (.+)$/gm, "<blockquote>$1</blockquote>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/(^|[^*])\*([^*\n]+)\*/g, "$1<em>$2</em>")
      .replace(/`([^`\n]+)`/g, "<code>$1</code>")
      .replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
    // lists
    src = src.replace(/(?:^|\n)((?:[-*] .+\n?)+)/g, (m, list) => {
      const items = list.trim().split("\n").map((l) => `<li>${l.replace(/^[-*] /, "")}</li>`).join("");
      return `\n<ul>${items}</ul>`;
    });
    src = src.replace(/(?:^|\n)((?:\d+\. .+\n?)+)/g, (m, list) => {
      const items = list.trim().split("\n").map((l) => `<li>${l.replace(/^\d+\. /, "")}</li>`).join("");
      return `\n<ol>${items}</ol>`;
    });
    // paragraphs
    const out = src
      .split(/\n{2,}/)
      .map((chunk) => {
        const t = chunk.trim();
        if (!t) return "";
        if (/^<(h[123]|ul|ol|blockquote|pre|\u0000BLOCK)/.test(t)) return t;
        return `<p>${t.replace(/\n/g, "<br>")}</p>`;
      })
      .join("");
    return out.replace(/\u0000BLOCK(\d+)\u0000/g, (_, i) => blocks[Number(i)]);
  }

  // ------------------------------------------------------------------- views
  function setView(view) {
    state.view = view;
    $$(".nav-item").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
    $$(".view").forEach((v) => v.classList.toggle("active", v.id === `view-${view}`));
    $("#viewTitle").textContent = { chat: "Chat", swarm: "Swarm Room", skills: "Skills", cron: "Automation", settings: "Settings" }[view];
    $("#app").classList.remove("sidebar-open");
    if (view === "swarm") { connectSwarmStream(); scheduleSwarmRender(); }
    if (view === "skills") loadSkills();
    if (view === "cron") loadCron();
    if (view === "settings") loadSettings();
  }

  function setConnection(ok, text) {
    $("#connDot").className = `dot ${ok ? "ok" : "bad"}`;
    $("#connText").textContent = text;
  }

  // ---------------------------------------------------------------- sessions
  function renderSessions() {
    const list = $("#sessionList");
    if (!state.sessions.length) {
      list.innerHTML = '<div class="empty">No sessions yet.</div>';
      return;
    }
    list.innerHTML = "";
    for (const s of state.sessions) {
      const row = document.createElement("button");
      row.className = `session-item ${s.id === state.sessionId ? "active" : ""}`;
      row.innerHTML = `<span class="title">${esc(s.title || "Untitled")}</span><span class="del" title="Delete">×</span>`;
      row.addEventListener("click", (e) => {
        if (e.target.classList.contains("del")) return;
        openSession(s.id);
      });
      row.querySelector(".del").addEventListener("click", async (e) => {
        e.stopPropagation();
        if (!confirm("Delete this session?")) return;
        await api(`/api/sessions/${s.id}`, { method: "DELETE" });
        if (state.sessionId === s.id) newSession(false);
        await loadSessions();
        toast("Session deleted");
      });
      list.appendChild(row);
    }
  }

  async function loadSessions() {
    try {
      const data = await api("/api/sessions");
      state.sessions = data.sessions || [];
      renderSessions();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function openSession(id) {
    try {
      const data = await api(`/api/sessions/${id}`);
      state.sessionId = id;
      renderSessions();
      const box = $("#messages");
      box.innerHTML = "";
      for (const msg of data.session?.messages || []) {
        if (msg.role === "user") addUserMessage(msg.content);
        else if (msg.role === "assistant") addAssistantMessage(msg.content);
      }
      if (!(data.session?.messages || []).length) welcome();
      setView("chat");
      scrollBottom();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function newSession(refresh = true) {
    try {
      const data = await api("/api/sessions", { method: "POST", body: JSON.stringify({ title: "New session" }) });
      state.sessionId = data.session.id;
      $("#messages").innerHTML = "";
      welcome();
      if (refresh) await loadSessions();
      renderSessions();
      setView("chat");
      $("#prompt").focus();
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ---------------------------------------------------------------- messages
  function welcome() {
    const box = $("#messages");
    const el = document.createElement("div");
    el.className = "msg msg-assistant";
    el.innerHTML = `<div class="avatar">E</div><div class="msg-body">
      <p><strong>EXELYN AGENT</strong> is ready.</p>
      <p class="hint">Ask for a task, paste an error, or describe what to build. Tool calls stream in as compact cards.</p>
    </div>`;
    box.appendChild(el);
  }

  function addUserMessage(text) {
    const el = document.createElement("div");
    el.className = "msg msg-user";
    el.innerHTML = `<div class="bubble">${esc(text)}</div>`;
    $("#messages").appendChild(el);
  }

  function addAssistantMessage(text = "") {
    const el = document.createElement("div");
    el.className = "msg msg-assistant";
    el.innerHTML = `<div class="avatar">E</div><div class="msg-body"><div class="stream-text"></div></div>`;
    $("#messages").appendChild(el);
    const target = el.querySelector(".stream-text");
    if (text) target.innerHTML = md(text);
    return { root: el, body: el.querySelector(".msg-body"), text: target };
  }

  function scrollBottom() {
    const box = $("#messages");
    box.scrollTop = box.scrollHeight;
  }

  function toolCard(body, { name, preview, args }) {
    const card = document.createElement("div");
    card.className = "tool-card";
    card.innerHTML = `<div class="tool-head">
        <span class="ti">▸</span><span class="tname">${esc(name)}</span>
        <span class="tprev">${esc(preview || "")}</span><span class="status"></span>
        <button class="chev" title="Toggle">⌄</button>
      </div>
      <div class="tool-body"><span class="tool-label">arguments</span><pre class="args"></pre>
      <div class="result-wrap" hidden><span class="tool-label">output</span><pre class="result"></pre></div></div>`;
    if (args) {
      let pretty = args;
      try { pretty = JSON.stringify(JSON.parse(args), null, 2); } catch (_) { /* keep raw */ }
      card.querySelector(".args").textContent = pretty;
    }
    card.querySelector(".chev").addEventListener("click", () => card.classList.toggle("open"));
    body.insertBefore(card, body.querySelector(".stream-text"));
    return card;
  }

  // -------------------------------------------------------------------- chat
  let pendingText = "";
  let raf = 0;

  function flushText(target) {
    if (!target) return;
    target.innerHTML = md(pendingText);
    scrollBottom();
  }

  async function sendMessage() {
    const input = $("#prompt");
    const text = input.value.trim();
    if (!text || state.busy) return;
    if (!state.sessionId) await newSession(false);
    input.value = "";
    input.style.height = "auto";
    state.busy = true;
    $("#send").disabled = true;
    $("#chatStatus").className = "chat-status";
    $("#chatStatus").textContent = "starting…";
    addUserMessage(text);
    const turn = addAssistantMessage("");
    pendingText = "";
    let currentCard = null;
    scrollBottom();

    try {
      const headers = { "Content-Type": "application/json" };
      if (token) headers["X-Exelyn-Token"] = token;
      const res = await fetch("/api/chat", {
        method: "POST",
        headers,
        body: JSON.stringify({ session_id: state.sessionId, message: text }),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => ({}));
        throw new Error(err.error || `HTTP ${res.status}`);
      }
      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const parts = buffer.split("\n\n");
        buffer = parts.pop() || "";
        for (const part of parts) {
          const line = part.split("\n").find((l) => l.startsWith("data: "));
          if (!line) continue;
          const evt = JSON.parse(line.slice(6));
          handleEvent(evt, turn, () => currentCard, (c) => (currentCard = c));
        }
      }
    } catch (err) {
      $("#chatStatus").className = "chat-status error";
      $("#chatStatus").textContent = err.message;
      turn.text.innerHTML = `<p style="color:var(--red)">${esc(err.message)}</p>`;
    } finally {
      state.busy = false;
      $("#send").disabled = false;
      flushText(turn.text);
      if (turn.text.textContent.trim()) turn.text.classList.remove("cursor");
      loadSessions();
      scrollBottom();
    }
  }

  function handleEvent(evt, turn, getCard, setCard) {
    if (evt.type === "session") {
      state.sessionId = evt.session_id;
      renderSessions();
    } else if (evt.type === "status") {
      $("#chatStatus").textContent = evt.status === "thinking" ? "thinking…" : "initializing agent…";
    } else if (evt.type === "delta") {
      pendingText += evt.text || "";
      turn.text.classList.add("cursor");
      if (!raf) {
        raf = requestAnimationFrame(() => {
          raf = 0;
          flushText(turn.text);
        });
      }
    } else if (evt.type === "delta_end") {
      flushText(turn.text);
    } else if (evt.type === "thinking") {
      const el = document.createElement("div");
      el.className = "thinking";
      el.textContent = evt.text || "";
      turn.body.insertBefore(el, turn.body.querySelector(".stream-text"));
      scrollBottom();
    } else if (evt.type === "tool_start") {
      setCard(toolCard(turn.body, evt));
      scrollBottom();
    } else if (evt.type === "tool_end") {
      let card = getCard();
      if (!card || card.classList.contains("done")) {
        card = toolCard(turn.body, { name: evt.name, preview: "" });
        setCard(card);
      }
      card.classList.add("done", "open");
      if (evt.is_error) card.classList.add("error");
      card.querySelector(".tprev").textContent = evt.duration ? `${Number(evt.duration).toFixed(2)}s` : "done";
      const result = card.querySelector(".result-wrap");
      result.hidden = false;
      card.querySelector(".result").textContent = evt.result || "";
      setCard(null);
      scrollBottom();
    } else if (evt.type === "error") {
      $("#chatStatus").className = "chat-status error";
      $("#chatStatus").textContent = evt.message;
      turn.text.innerHTML += `<p style="color:var(--red)">${esc(evt.message)}</p>`;
    } else if (evt.type === "swarm.started") {
      state.swarmSelected = "";
      renderSwarmRoom();
      setView("swarm");
      toast("Multi-agent mission detected — opening the Swarm Room");
    } else if (evt.type === "done") {
      $("#chatStatus").textContent = "";
      if (!pendingText && evt.text) {
        pendingText = evt.text;
        flushText(turn.text);
      }
      if (evt.swarm) renderSwarmRoom();
    }
  }

  // ------------------------------------------------------------------ skills
  async function loadSkills() {
    const grid = $("#skillsGrid");
    grid.innerHTML = '<div class="empty">Loading skills…</div>';
    try {
      const data = await api("/api/skills");
      const skills = data.skills || [];
      if (!skills.length) {
        grid.innerHTML = '<div class="empty">No skills found.</div>';
        return;
      }
      grid.innerHTML = "";
      for (const s of skills) {
        const card = document.createElement("div");
        card.className = "card";
        card.innerHTML = `<h3>${esc(s.name)}</h3><p>${esc(s.description || "No description.")}</p>
          <div class="meta"><span class="badge">${esc(s.category)}</span>
          <span class="badge ${s.enabled ? "on" : "off"}">${s.enabled ? "enabled" : "disabled"}</span>
          <button class="btn small" style="margin-left:auto">${s.enabled ? "Disable" : "Enable"}</button></div>`;
        card.querySelector("button").addEventListener("click", async () => {
          try {
            await api("/api/skills/toggle", { method: "POST", body: JSON.stringify({ path: s.path, enabled: !s.enabled }) });
            loadSkills();
          } catch (err) {
            toast(err.message, true);
          }
        });
        grid.appendChild(card);
      }
    } catch (err) {
      grid.innerHTML = `<div class="empty">${esc(err.message)}</div>`;
    }
  }

  // -------------------------------------------------------------------- cron
  async function loadCron() {
    const box = $("#cronList");
    box.innerHTML = '<div class="empty">Loading jobs…</div>';
    try {
      const data = await api("/api/cron");
      const jobs = data.jobs || [];
      if (!jobs.length) {
        box.innerHTML = '<div class="empty">No scheduled jobs yet.</div>';
        return;
      }
      box.innerHTML = "";
      for (const j of jobs) {
        const el = document.createElement("div");
        el.className = "job";
        el.innerHTML = `<div class="jmain"><div class="jname">${esc(j.name || j.id)}</div>
          <div class="jmeta">${esc(j.schedule)} · ${j.enabled ? "enabled" : "paused"}${j.next_run ? " · next " + esc(j.next_run) : ""}</div></div>
          <div class="jacts">
            <button class="btn small" data-act="run">Run</button>
            <button class="btn small" data-act="${j.enabled ? "pause" : "resume"}">${j.enabled ? "Pause" : "Resume"}</button>
            <button class="btn small" data-act="delete">Delete</button>
          </div>`;
        el.querySelectorAll("button").forEach((b) =>
          b.addEventListener("click", async () => {
            try {
              if (b.dataset.act === "delete" && !confirm("Delete this job?")) return;
              await api(`/api/cron/${j.id}/${b.dataset.act}`, { method: "POST", body: "{}" });
              loadCron();
            } catch (err) {
              toast(err.message, true);
            }
          })
        );
        box.appendChild(el);
      }
    } catch (err) {
      box.innerHTML = `<div class="empty">${esc(err.message)}</div>`;
    }
  }

  // ---------------------------------------------------------------- settings
  async function loadSettings() {
    try {
      const data = await api("/api/state");
      state.settings = data.settings || {};
      state.providers = data.providers || [];
      state.swarmRoles = data.swarm?.roles || state.swarmRoles;
      renderPortals(data.portals);
      renderSwarmModels();
      state.cwd = data.cwd || "";
      $("#modelChip").textContent = state.settings.model || "no model";
      $("#cwdChip").textContent = state.cwd.split("/").slice(-2).join("/");
      $("#cwdChip").title = state.cwd;
      $("#infoCwd").textContent = state.cwd;
      $("#infoHome").textContent = data.home || "";
      $("#infoVersion").textContent = data.version || "dev";
      $("#settingsHome").textContent = data.home || "~/.exelyn";
      const select = $("#provider");
      select.innerHTML = "";
      for (const p of state.providers) {
        const opt = document.createElement("option");
        opt.value = p.id;
        opt.textContent = p.label;
        select.appendChild(opt);
      }
      select.value = state.settings.provider || "auto";
      $("#model").value = state.settings.model || "";
      $("#baseUrl").value = state.settings.base_url || "";
      $("#keyState").textContent = state.settings.has_key ? "A key is already configured." : "No key configured yet.";
      fillModels();
    } catch (err) {
      toast(err.message, true);
    }
  }

  function fillModels() {
    const providerId = $("#provider").value;
    const provider = state.providers.find((p) => p.id === providerId);
    const list = $("#modelOptions");
    list.innerHTML = "";
    for (const m of provider?.models || []) {
      const opt = document.createElement("option");
      opt.value = m;
      list.appendChild(opt);
    }
    if (!$("#baseUrl").value && provider?.base_url) $("#baseUrl").placeholder = provider.base_url;
    const hint = $("#providerHint");
    if (hint) {
      if (providerId === "exelyn") {
        hint.textContent = "Uses the active portal login. Type a model id from `exelyn model`, for example anthropic/claude-sonnet-4.6.";
      } else if (providerId === "custom") {
        hint.textContent = "Any OpenAI-compatible endpoint. Set the Base URL and API key below.";
      } else if (providerId === "auto") {
        hint.textContent = "Detects the provider from your configured keys and environment.";
      } else {
        hint.textContent = "";
      }
    }
  }

  let portalPollTimer = null;

  function renderPortals(data) {
    const payload = data?.portals && !Array.isArray(data.portals) ? data.portals : data;
    state.portals = payload?.portals || [];
    state.activePortal = payload?.active || "";
    const list = $("#portalList");
    if (!list) return;
    list.innerHTML = "";
    for (const p of state.portals) {
      const card = document.createElement("div");
      card.className = "portal-card" + (p.id === state.activePortal ? " active" : "");
      const recommended = p.recommended ? '<span class="badge rec">Recommended</span>' : "";
      const connected = p.connected
        ? '<span class="badge on">Connected</span>'
        : '<span class="badge">Not connected</span>';
      const active = p.id === state.activePortal ? '<span class="badge active">Active</span>' : "";
      const dashboard = p.dashboard_url
        ? `<a class="portal-link" href="${esc(p.dashboard_url)}" target="_blank" rel="noopener">Dashboard ↗</a>`
        : "";
      const useBtn = p.id === state.activePortal
        ? ""
        : '<button class="btn small" data-action="use" type="button">Use</button>';
      const deviceBtn = (p.auth_kind === "device" || p.auth_kind === "legacy_device")
        ? '<button class="btn primary small" data-action="device" type="button">Approve in browser</button>'
        : "";
      const detectBtn = p.auth_kind === "api_key"
        ? '<button class="btn small" data-action="detect" type="button">Auto-detect local key</button>'
        : "";
      card.innerHTML = `
        <div class="portal-card-head">
          <div class="portal-title">
            <span class="portal-name">${esc(p.label)}</span>
            ${recommended}${active}
          </div>
          <div class="portal-badges">${connected}</div>
        </div>
        <p class="portal-desc">${esc(p.description || "")}</p>
        <div class="portal-meta-row">
          <code>${esc(p.id)}</code>
          <code>${esc(p.api_key_supported ? p.env_var : p.auth_kind)}</code>
          ${dashboard}
        </div>
        <div class="portal-actions">
          ${useBtn}${deviceBtn}${detectBtn}
          <button class="btn small" data-action="models" type="button">Load models</button>
        </div>
        ${p.api_key_supported ? `<div class="portal-key-row">
          <input type="password" data-role="key" placeholder="${esc(p.key_prefix || "API key")}..." autocomplete="off" />
          <button class="btn small" data-action="connect" type="button">Save &amp; connect</button>
        </div>` : ""}
        <div class="portal-models" data-role="models" hidden></div>`;
      card.querySelector('[data-action="use"]')?.addEventListener("click", () => selectPortal(p.id));
      card.querySelector('[data-action="device"]')?.addEventListener("click", () => startPortalDevice(p.id));
      card.querySelector('[data-action="connect"]')?.addEventListener("click", () => connectPortalKey(p.id));
      card.querySelector('[data-action="detect"]')?.addEventListener("click", () => autoDetectPortal(p.id));
      card.querySelector('[data-action="models"]')?.addEventListener("click", () => loadPortalModels(p.id));
      const keyInput = card.querySelector('[data-role="key"]');
      keyInput?.addEventListener("keydown", (event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          connectPortalKey(p.id);
        }
      });
      list.appendChild(card);
    }
    const hint = $("#portalHint");
    if (hint) {
      hint.textContent = "Pick a portal, connect with browser approval or an API key, then choose a model in Settings. Switching portals keeps every saved login.";
    }
  }

  async function selectPortal(id) {
    try {
      const data = await api("/api/portal/select", { method: "POST", body: JSON.stringify({ id }) });
      renderPortals(data);
      const active = state.portals.find((p) => p.id === state.activePortal);
      toast(`Active portal: ${active?.label || id}`);
      await loadSettings();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function connectPortalKey(id) {
    const card = [...document.querySelectorAll(".portal-card")].find((el) =>
      el.querySelector(".portal-name")?.textContent === (state.portals.find((p) => p.id === id)?.label || "")
    );
    const input = card?.querySelector('[data-role="key"]');
    const key = (input?.value || "").trim();
    if (!key) {
      await autoDetectPortal(id);
      return;
    }
    try {
      const data = await api("/api/portal/connect", {
        method: "POST",
        body: JSON.stringify({ id, api_key: key }),
      });
      if (input) input.value = "";
      renderPortals(data);
      const models = data.models || [];
      toast(`Connected to ${data.label || id}${models.length ? ` · ${models.length} models` : ""}`);
      await loadSettings();
      if (models.length) {
        const target = [...document.querySelectorAll(".portal-card")].find((el) =>
          el.querySelector(".portal-name")?.textContent === (data.label || "")
        );
        renderPortalModels(target, models);
      }
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function autoDetectPortal(id) {
    const portal = state.portals.find((p) => p.id === id);
    const card = [...document.querySelectorAll(".portal-card")].find((el) =>
      el.querySelector(".portal-name")?.textContent === (portal?.label || "")
    );
    const input = card?.querySelector('[data-role="key"]');
    try {
      const data = await api("/api/portal/discover", {
        method: "POST",
        body: JSON.stringify({ id }),
      });
      renderPortals(data);
      if (data.found) {
        const models = data.models || [];
        toast(`Imported ${portal?.label || id} key from ${data.source || "local config"}${models.length ? ` · ${models.length} models` : ""}`);
        await loadSettings();
        if (models.length) {
          const target = [...document.querySelectorAll(".portal-card")].find((el) =>
            el.querySelector(".portal-name")?.textContent === (portal?.label || "")
          );
          renderPortalModels(target, models);
        }
        return;
      }
      const url = portal?.signup_url || portal?.dashboard_url || portal?.portal_url;
      if (url) window.open(url, "_blank", "noopener");
      toast(`No local ${portal?.label || id} key found. Paste one from the dashboard.`, true);
      const freshCard = [...document.querySelectorAll(".portal-card")].find((el) =>
        el.querySelector(".portal-name")?.textContent === (portal?.label || "")
      );
      freshCard?.querySelector('[data-role="key"]')?.focus();
    } catch (err) {
      toast(err.message, true);
      input?.focus();
    }
  }

  function renderPortalModels(card, models) {
    const box = card?.querySelector('[data-role="models"]');
    if (!box) return;
    box.hidden = false;
    box.innerHTML = models.length
      ? models.slice(0, 60).map((m) => `<code>${esc(m)}</code>`).join("")
      : '<span class="hint">No models returned.</span>';
    if (models.length > 60) box.insertAdjacentHTML("beforeend", `<span class="hint">+${models.length - 60} more</span>`);
  }

  async function loadPortalModels(id) {
    try {
      const data = await api(`/api/portal/models?id=${encodeURIComponent(id)}`);
      const portal = state.portals.find((p) => p.id === id);
      const card = [...document.querySelectorAll(".portal-card")].find((el) =>
        el.querySelector(".portal-name")?.textContent === (portal?.label || "")
      );
      renderPortalModels(card, data.models || []);
      toast(`${data.count || 0} models from ${portal?.label || id}`);
    } catch (err) {
      toast(err.message, true);
    }
  }

  function hidePortalModal() {
    if (portalPollTimer) clearInterval(portalPollTimer);
    portalPollTimer = null;
    $("#portalModal").hidden = true;
  }

  async function startPortalDevice(id) {
    try {
      const data = await api("/api/portal/device/start", {
        method: "POST",
        body: JSON.stringify({ id }),
      });
      $("#portalModal").hidden = false;
      $("#portalDeviceLink").href = data.verification_uri_complete;
      $("#portalDeviceCode").textContent = data.user_code;
      $("#portalDeviceStatus").textContent = "Waiting for approval…";
      window.open(data.verification_uri_complete, "_blank", "noopener");
      if (portalPollTimer) clearInterval(portalPollTimer);
      const interval = Math.max(2, Number(data.interval) || 5) * 1000;
      portalPollTimer = setInterval(async () => {
        try {
          const poll = await api("/api/portal/device/poll", {
            method: "POST",
            body: JSON.stringify({ id, device_code: data.device_code }),
          });
          if (poll.status === "approved") {
            hidePortalModal();
            renderPortals(poll);
            toast(`Connected to ${data.label || id}`);
            await loadSettings();
          } else {
            $("#portalDeviceStatus").textContent = "Waiting for approval…";
          }
        } catch (err) {
          hidePortalModal();
          toast(err.message, true);
        }
      }, interval);
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function refreshPortals() {
    try {
      const data = await api("/api/portals");
      renderPortals(data);
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ------------------------------------------------------------------- swarm
  const SWARM_ACTIVE = new Set(["thinking", "coding", "running_tool", "waiting"]);
  const SWARM_LABELS = {
    idle: "IDLE", waiting: "WAITING", thinking: "THINKING", coding: "CODING",
    running_tool: "RUNNING TOOL", done: "COMPLETED", error: "ERROR",
  };
  const SWARM_ACCESSORY = { lead: "♛", architect: "⌁", frontend: "◈", backend: "⚙", researcher: "⌕", qa: "⚗" };
  const SWARM_FALLBACK = [
    { id: "lead", label: "Lead", name: "Tuxedo Lead", display: "Exelyn Tuxedo Cat", breed: "Tuxedo", breed_role: "Lead / Orchestrator", personality: "Decisive, orderly, keeps every cat on the mission.", color: "#E5E7EB", badge: "[LEAD]" },
    { id: "architect", label: "Architect", name: "Siamese Architect", display: "Siamese Blueprint Cat", breed: "Siamese", breed_role: "Architect", personality: "Precise, clever, draws the system before the first line of code.", color: "#06B6D4", badge: "[ARCH]" },
    { id: "frontend", label: "Frontend", name: "Calico Frontend", display: "Calico Artist Cat", breed: "Calico", breed_role: "Frontend", personality: "Creative, expressive, paints the interface with colour.", color: "#8B5CF6", badge: "[UI]" },
    { id: "backend", label: "Backend", name: "Russian Blue Backend", display: "Russian Blue Engineer Cat", breed: "Russian Blue", breed_role: "Backend", personality: "Calm, sturdy, builds the server, database, and API.", color: "#10B981", badge: "[API]" },
    { id: "researcher", label: "Researcher", name: "Ginger Tabby Researcher", display: "Ginger Tabby Explorer Cat", breed: "Ginger Tabby", breed_role: "Researcher", personality: "Curious, nimble, hunts documentation and signals in the noise.", color: "#38BDF8", badge: "[DOCS]" },
    { id: "qa", label: "QA", name: "Void QA", display: "Black Void Security Cat", breed: "Void", breed_role: "QA / Tester", personality: "Meticulous, watchful, hunts bugs before they reach the user.", color: "#F59E0B", badge: "[TEST]" },
  ];

  function swarmRole(id) {
    return state.swarmRoles.find((role) => role.id === id) || SWARM_FALLBACK.find((role) => role.id === id) || {
      id, label: id, name: `Exelyn ${id}`, display: `Exelyn ${id} Cat`, breed: id, breed_role: id,
      personality: "", color: "#A1A1AA", badge: `[${String(id).toUpperCase()}]`,
    };
  }

  function connectSwarmStream() {
    if (state.swarmSource) return;
    const query = token ? `?token=${encodeURIComponent(token)}` : "";
    const source = new EventSource(`/api/swarm/stream${query}`);
    state.swarmSource = source;
    source.onmessage = (event) => {
      try { applySwarmEvent(JSON.parse(event.data)); } catch (_) { /* ignore malformed frame */ }
    };
  }

  function renderSwarmRoom() {
    const card = $("#swarmRoom");
    if (!card) return;
    const swarm = state.swarm;
    const agents = swarm?.agents || {};
    const active = Object.values(agents).filter((agent) => SWARM_ACTIVE.has(agent.status)).length;
    const total = Number(swarm?.total || 5);
    const done = !!swarm?.done;
    const live = !!swarm && !done;
    card.classList.toggle("live", live);
    $("#swarmRoomText").textContent = !swarm
      ? "idle · waiting for a mission"
      : done
        ? (swarm.error ? "failed · open room" : `complete · ${total} cats`)
        : `live · ${active} active · ${Number(swarm.progress || 0)}%`;
    $("#swarmRoomCount").textContent = swarm ? `${Object.keys(agents).length}/${total}` : "0";
    const badge = $("#swarmNavBadge");
    if (badge) {
      badge.hidden = !swarm;
      badge.textContent = swarm ? (done ? String(total) : String(active)) : "0";
    }
  }

  function scheduleSwarmRender() {
    if (state.swarmRenderQueued) return;
    state.swarmRenderQueued = true;
    requestAnimationFrame(() => {
      state.swarmRenderQueued = false;
      renderSwarm();
    });
  }

  function applySwarmEvent(event) {
    if (!event || !event.type) return;
    if (event.type === "run.started") {
      state.swarm = {
        runId: event.run_id || "", task: event.task || "", startedAt: Date.now(),
        agents: {}, order: [], total: event.total_agents || 5, completed: 0,
        progress: 0, done: false, error: "", simulated: !!event.simulated,
        summary: "", reportPath: "",
      };
      state.swarmSelected = "";
    }
    if (!state.swarm) {
      state.swarm = {
        runId: event.run_id || "", task: "", startedAt: Date.now(), agents: {}, order: [],
        total: 5, completed: 0, progress: 0, done: false, error: "", simulated: false,
        summary: "", reportPath: "",
      };
    }
    if (event.type === "agent") {
      const id = event.agent_id || event.role;
      if (!id) return;
      const previous = state.swarm.agents[id] || {};
      if (!previous.role) state.swarm.order.push(id);
      const merged = { ...previous, ...event };
      if (!event.preview && previous.preview) merged.preview = previous.preview;
      state.swarm.agents[id] = merged;
    } else if (event.type === "run.progress") {
      state.swarm.completed = Number(event.completed || 0);
      state.swarm.total = Number(event.total || state.swarm.total || 5);
      state.swarm.progress = Number(event.progress || 0);
    } else if (event.type === "run.done") {
      state.swarm.done = true;
      state.swarm.progress = 100;
      state.swarm.summary = event.summary || "";
      state.swarm.reportPath = event.report_path || "";
      state.swarm.simulated = !!event.simulated;
      toast("Swarm complete");
    } else if (event.type === "run.error") {
      state.swarm.done = true;
      state.swarm.error = event.message || "Swarm failed";
      toast(state.swarm.error, true);
    }
    scheduleSwarmRender();
    if (state.swarmSelected) renderAgentInspector();
  }

  function pixelRects(frame) {
    return (frame || []).flatMap((row, y) =>
      row.map((color, x) => color
        ? `<rect x="${x}" y="${y}" width="1.02" height="1.02" fill="${esc(color)}"/>`
        : ""
      ).join("")
    ).join("");
  }

  function catSvg(role, status) {
    const sprite = state.swarmSprites?.[role.id];
    const frames = sprite?.frames;
    if (!frames) {
      return `<svg class="cat-svg cat-placeholder" viewBox="0 0 20 20" role="img" aria-label="${esc(role.display || role.name)} ${esc(status)}">
        <rect x="4" y="5" width="12" height="10" fill="${esc(role.color || "#52525B")}"/>
        <rect x="6" y="3" width="3" height="4" fill="${esc(role.color || "#52525B")}"/>
        <rect x="11" y="3" width="3" height="4" fill="${esc(role.color || "#52525B")}"/>
        <rect x="7" y="8" width="2" height="2" fill="#FACC15"/>
        <rect x="11" y="8" width="2" height="2" fill="#FACC15"/>
      </svg>`;
    }
    const working = ["thinking", "coding", "running_tool"].includes(status);
    const keys = status === "done" ? ["done"]
      : status === "error" ? ["done"]
      : working ? ["working_a", "working_b"]
      : ["idle_a", "idle_b"];
    const groups = keys.map((key, index) =>
      `<g class="cat-frame ${index ? "frame-b" : "frame-a"}">${pixelRects(frames[key])}</g>`
    ).join("");
    const overlays = {
      thinking: `<g class="cat-thought"><rect x="15" y="2" width="1" height="1"/><rect x="16" y="1" width="1" height="1"/><rect x="17" y="0" width="1" height="1"/><rect x="18" y="1" width="1" height="1"/></g>`,
      coding: `<rect class="cat-screen-glow" x="3" y="17" width="14" height="3"/>`,
      running_tool: `<rect class="cat-visor-glow" x="3" y="5" width="14" height="2"/>`,
      done: `<g class="cat-confetti"><rect x="1" y="2" width="1" height="1"/><rect x="3" y="0" width="1" height="1"/><rect x="18" y="0" width="1" height="1"/><rect x="19" y="7" width="1" height="1"/><rect x="2" y="9" width="1" height="1"/></g>`,
    }[status] || "";
    return `<svg class="cat-svg status-${esc(status)}" viewBox="0 0 20 20" role="img" aria-label="${esc(sprite.display || role.display)} · ${esc(sprite.role || role.breed_role)} · ${esc(status)}" shape-rendering="crispEdges">
      ${groups}${overlays}
    </svg>`;
  }

  function swarmCard(agent) {
    const role = swarmRole(agent.role || agent.agent_id);
    const status = agent.status || "idle";
    const active = SWARM_ACTIVE.has(status);
    const label = SWARM_LABELS[status] || String(status).toUpperCase();
    const selected = state.swarmSelected === role.id;
    const action = agent.current_action || "Waiting for the mission…";
    const thought = agent.thought_snippet || "No thought stream yet.";
    const logs = (agent.log || []).slice(-2);
    const elapsed = Number(agent.elapsed_sec || 0).toFixed(1);
    const progress = Math.max(0, Math.min(100, Number(agent.progress || 0)));
    return `<article class="swarm-cat ${active ? "active" : ""} ${selected ? "selected" : ""} status-${esc(status)}" data-role="${esc(role.id)}" style="--role-color:${esc(role.color)}">
      <div class="swarm-cat-head">
        <span class="swarm-live"></span>
        <span class="swarm-cat-name">${esc(role.display || role.name)}</span>
        <span class="swarm-cat-badge">${esc(role.badge)}</span>
        <span class="swarm-cat-time">${elapsed}s</span>
      </div>
      <div class="swarm-breed">${esc(role.breed || role.label)} · ${esc(role.breed_role || role.label)}</div>
      <div class="cat-stage">
        ${catSvg(role, status)}
        <div class="cat-side">
          <span class="swarm-pill">${status === "done" ? "✓ " : ""}${esc(label)}</span>
          <div class="swarm-action" title="${esc(action)}">${esc(action)}</div>
          ${agent.target_file ? `<div class="swarm-target">▸ ${esc(agent.target_file)}</div>` : ""}
          ${agent.tool_name ? `<div class="swarm-tool">⚡ ${esc(agent.tool_name)}</div>` : ""}
          <div class="swarm-thought">${esc(thought)}</div>
          <div class="swarm-log">${logs.map((line) => `<div>› ${esc(line)}</div>`).join("") || '<div>› waiting for first tool</div>'}</div>
        </div>
      </div>
      <div class="swarm-bar"><span style="width:${progress}%"></span></div>
      <div class="swarm-cat-foot"><span>${esc(SWARM_ACCESSORY[role.id] || "·")} ${esc(role.label)}</span><span class="pct">${progress}%</span></div>
    </article>`;
  }

  function renderSwarm() {
    const grid = $("#swarmGrid");
    if (!grid) return;
    const swarm = state.swarm;
    const roles = state.swarmRoles.length ? state.swarmRoles : SWARM_FALLBACK;
    const agents = roles.map((role) => (swarm?.agents?.[role.id]) || {
      role: role.id, agent_id: role.id, name: role.name, status: "idle", progress: 0,
      current_action: "Waiting for a mission…", thought_snippet: "", log: [], elapsed_sec: 0,
    });
    const active = agents.filter((agent) => SWARM_ACTIVE.has(agent.status)).length;
    const progress = swarm?.done ? 100 : Number(swarm?.progress || 0);
    const elapsed = Math.max(0, ...agents.map((agent) => Number(agent.elapsed_sec || 0)));
    $("#swarmActive").textContent = String(active);
    $("#swarmProgress").textContent = `${progress}%`;
    $("#swarmElapsed").textContent = `${elapsed.toFixed(1)}s`;
    $("#swarmProgressBar").style.width = `${progress}%`;
    $("#swarmTask").textContent = swarm?.task || "Five specialists, one mission. Launch a swarm and watch the cats work in parallel.";
    grid.innerHTML = agents.map(swarmCard).join("");
    grid.querySelectorAll(".swarm-cat").forEach((card) => {
      card.addEventListener("click", () => selectSwarmAgent(card.dataset.role));
    });
    const summary = $("#swarmSummary");
    if (swarm?.summary || swarm?.error) {
      summary.hidden = false;
      summary.innerHTML = swarm.error
        ? `<strong>Swarm error.</strong> ${esc(swarm.error)}`
        : `<strong>${esc(swarm.summary)}</strong>${swarm.reportPath ? `<br><span class="hint">Report:</span> <code>${esc(swarm.reportPath)}</code>` : ""}`;
    } else {
      summary.hidden = true;
    }
    renderSwarmRoom();
  }

  function switchInspectorTab(panel) {
    $$(".tab").forEach((tab) => tab.classList.toggle("active", tab.dataset.panel === panel));
    $$(".panel").forEach((item) => item.classList.toggle("active", item.id === `panel-${panel}`));
    if (panel === "logs") loadLogs();
  }

  function selectSwarmAgent(roleId) {
    state.swarmSelected = roleId;
    switchInspectorTab("agent");
    renderAgentInspector();
    scheduleSwarmRender();
    if (window.innerWidth <= 1180) $("#app").classList.add("inspector-open");
  }

  function renderAgentInspector() {
    const box = $("#agentInspector");
    if (!box) return;
    const agent = state.swarm?.agents?.[state.swarmSelected];
    if (!agent) {
      $("#agentName").textContent = "No cat selected";
      $("#agentStatus").textContent = "";
      box.innerHTML = '<p class="empty">Click a cat card to inspect its live thoughts, tools, and file preview.</p>';
      return;
    }
    const role = swarmRole(agent.role || agent.agent_id);
    const status = agent.status || "idle";
    $("#agentName").textContent = role.display || agent.name || role.name;
    $("#agentStatus").textContent = `${SWARM_LABELS[status] || status} · ${Number(agent.elapsed_sec || 0).toFixed(1)}s`;
    const tools = (agent.log || []).map((line) => `<div>${esc(line)}</div>`).join("") || "<div>No tool calls yet.</div>";
    box.innerHTML = `
      <div class="block"><span class="block-label">Breed & role</span><pre>${esc(role.display || role.name)} · ${esc(role.breed_role || role.label)}</pre></div>
      <div class="block"><span class="block-label">Personality</span><pre>${esc(role.personality || role.focus || "")}</pre></div>
      <div class="block"><span class="block-label">Current action</span><pre>${esc(agent.current_action || "Waiting…")}</pre></div>
      <div class="block"><span class="block-label">Thought stream</span><pre>${esc(agent.thought_snippet || "No thought stream yet.")}</pre></div>
      <div class="block"><span class="block-label">Tool calls</span><div class="agent-tools">${tools}</div></div>
      ${agent.target_file ? `<div class="block"><span class="block-label">Target file</span><pre>${esc(agent.target_file)}</pre></div>` : ""}
      <div class="block"><span class="block-label">Live preview</span><pre>${esc(agent.preview || "No file preview yet.")}</pre></div>`;
  }

  function renderSwarmModels() {
    const box = $("#swarmRoleModels");
    if (!box) return;
    const roles = state.swarmRoles.length ? state.swarmRoles : SWARM_FALLBACK;
    box.innerHTML = roles.map((role) => {
      const providers = state.providers.map((provider) =>
        `<option value="${esc(provider.id)}" ${provider.id === role.provider ? "selected" : ""}>${esc(provider.label)}</option>`
      ).join("");
      return `<div class="swarm-role-row" data-role="${esc(role.id)}" style="--role-color:${esc(role.color)}">
        <div class="role-name" title="${esc(role.display || role.name || role.label)}"><span class="role-dot"></span>${esc(role.name || role.label)}</div>
        <select data-role="provider"><option value="">inherit provider</option>${providers}</select>
        <input data-role="model" value="${esc(role.model || "")}" placeholder="inherit main model" autocomplete="off" />
      </div>`;
    }).join("");
  }

  async function loadSwarmSprites() {
    try {
      const data = await api("/api/swarm/sprites");
      const map = {};
      for (const role of data.roles || []) map[role.id] = role;
      state.swarmSprites = map;
      scheduleSwarmRender();
    } catch (_) {
      // The placeholder cat keeps the board usable while the local API starts.
    }
  }

  async function loadSwarmModels() {
    try {
      const data = await api("/api/swarm/settings");
      state.swarmRoles = data.roles || state.swarmRoles;
      renderSwarmModels();
      scheduleSwarmRender();
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function saveSwarmModels() {
    const roles = {};
    $$(".swarm-role-row").forEach((row) => {
      const model = row.querySelector('[data-role="model"]').value.trim();
      const provider = row.querySelector('[data-role="provider"]').value;
      if (model) roles[row.dataset.role] = { model, provider };
    });
    try {
      const data = await api("/api/swarm/settings", { method: "POST", body: JSON.stringify({ roles }) });
      state.swarmRoles = data.roles || state.swarmRoles;
      renderSwarmModels();
      $("#swarmModelsState").textContent = "Saved.";
      toast("Swarm role models saved");
    } catch (err) {
      $("#swarmModelsState").textContent = err.message;
      toast(err.message, true);
    }
  }

  // ------------------------------------------------------------------- files
  async function loadFiles(path = ".") {
    try {
      const data = await api(`/api/files?path=${encodeURIComponent(path)}`);
      state.filesPath = data.path;
      state.filesParent = data.path.includes("/") ? data.path.split("/").slice(0, -1).join("/") : ".";
      $("#filesPath").textContent = data.path || ".";
      $("#fileViewer").hidden = true;
      const list = $("#filesList");
      list.innerHTML = "";
      for (const e of data.entries || []) {
        const row = document.createElement("button");
        row.className = "file-row";
        row.innerHTML = `<span class="fi">${e.dir ? "▸" : "·"}</span><span>${esc(e.name)}</span>
          <span class="fs">${e.dir ? "" : fmtSize(e.size)}</span>`;
        row.addEventListener("click", () => (e.dir ? loadFiles(e.rel) : openFile(e.rel)));
        list.appendChild(row);
      }
    } catch (err) {
      toast(err.message, true);
    }
  }

  async function openFile(path) {
    try {
      const data = await api(`/api/file?path=${encodeURIComponent(path)}`);
      const viewer = $("#fileViewer");
      viewer.textContent = data.content;
      viewer.hidden = false;
    } catch (err) {
      toast(err.message, true);
    }
  }

  const fmtSize = (n) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`);

  // ---------------------------------------------------------------- terminal
  async function runCommand(command) {
    const out = $("#termOut");
    out.insertAdjacentHTML("beforeend", `<div><span class="cmd">$ ${esc(command)}</span></div>`);
    out.scrollTop = out.scrollHeight;
    try {
      const data = await api("/api/terminal", { method: "POST", body: JSON.stringify({ command }) });
      const cls = data.exit_code === 0 ? "" : "err";
      out.insertAdjacentHTML("beforeend", `<div class="${cls}">${esc(data.output || "(no output)")}</div>`);
    } catch (err) {
      out.insertAdjacentHTML("beforeend", `<div class="err">${esc(err.message)}</div>`);
    }
    out.scrollTop = out.scrollHeight;
  }

  // -------------------------------------------------------------------- logs
  async function loadLogs() {
    try {
      const data = await api("/api/logs");
      const box = $("#logList");
      box.innerHTML = "";
      for (const e of (data.events || []).slice().reverse()) {
        const t = new Date(e.ts * 1000).toLocaleTimeString();
        box.insertAdjacentHTML(
          "beforeend",
          `<div class="log-row"><span class="ts">${t}</span><span class="ev">${esc(e.event)}</span><span class="de">${esc(e.detail || "")}</span></div>`
        );
      }
    } catch (err) {
      toast(err.message, true);
    }
  }

  // ------------------------------------------------------------------- wiring
  function wire() {
    $$(".nav-item").forEach((b) => b.addEventListener("click", () => setView(b.dataset.view)));
    $("#newSession").addEventListener("click", () => newSession());
    $("#openSidebar").addEventListener("click", () => $("#app").classList.add("sidebar-open"));
    $("#closeSidebar").addEventListener("click", () => $("#app").classList.remove("sidebar-open"));
    $("#toggleInspector").addEventListener("click", () => {
      const app = $("#app");
      if (window.innerWidth <= 1180) app.classList.toggle("inspector-open");
      else app.classList.toggle("inspector-hidden");
    });

    const input = $("#prompt");
    input.addEventListener("input", () => {
      input.style.height = "auto";
      input.style.height = Math.min(input.scrollHeight, 200) + "px";
    });
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        sendMessage();
      }
    });
    $("#send").addEventListener("click", sendMessage);
    document.addEventListener("keydown", (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setView("chat");
        input.focus();
      }
      if (e.key === "Escape") {
        $("#app").classList.remove("sidebar-open", "inspector-open");
      }
    });

    $$(".tab").forEach((tab) =>
      tab.addEventListener("click", () => switchInspectorTab(tab.dataset.panel))
    );

    $("#refreshSkills").addEventListener("click", loadSkills);
    $("#refreshCron").addEventListener("click", loadCron);
    $("#refreshLogs").addEventListener("click", loadLogs);
    $("#filesUp").addEventListener("click", () => loadFiles(state.filesParent));

    $("#cronForm").addEventListener("submit", async (e) => {
      e.preventDefault();
      try {
        await api("/api/cron", {
          method: "POST",
          body: JSON.stringify({
            name: $("#cronName").value,
            schedule: $("#cronSchedule").value,
            prompt: $("#cronPrompt").value,
          }),
        });
        $("#cronName").value = "";
        $("#cronPrompt").value = "";
        toast("Job created");
        loadCron();
      } catch (err) {
        toast(err.message, true);
      }
    });

    $("#swarmForm")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const task = $("#swarmInput").value.trim();
      if (!task) return;
      try {
        await api("/api/swarm", {
          method: "POST",
          body: JSON.stringify({ task, simulate: $("#swarmSimulate").checked }),
        });
        state.swarm = null;
        state.swarmSelected = "";
        renderSwarm();
        connectSwarmStream();
        setView("swarm");
        toast("Swarm launched");
      } catch (err) {
        toast(err.message, true);
      }
    });
    $("#swarmToggle")?.addEventListener("click", () => setView("chat"));
    $("#swarmRoom")?.addEventListener("click", () => setView("swarm"));
    $("#saveSwarmModels")?.addEventListener("click", saveSwarmModels);
    $("#portalRefresh")?.addEventListener("click", refreshPortals);
    $("#portalModalClose")?.addEventListener("click", hidePortalModal);
    $("#portalModal")?.addEventListener("click", (event) => {
      if (event.target === $("#portalModal")) hidePortalModal();
    });
    $("#provider").addEventListener("change", fillModels);
    $("#settingsForm").addEventListener("submit", async (e) => {
      e.preventDefault();
      try {
        const data = await api("/api/settings", {
          method: "POST",
          body: JSON.stringify({
            provider: $("#provider").value,
            model: $("#model").value,
            api_key: $("#apiKey").value,
            base_url: $("#baseUrl").value,
          }),
        });
        $("#apiKey").value = "";
        $("#settingsState").textContent = "Saved.";
        state.settings = data.settings;
        $("#modelChip").textContent = state.settings.model || "no model";
        $("#keyState").textContent = state.settings.has_key ? "A key is already configured." : "No key configured yet.";
        toast("Settings saved");
      } catch (err) {
        $("#settingsState").textContent = err.message;
        toast(err.message, true);
      }
    });

    $("#termForm").addEventListener("submit", (e) => {
      e.preventDefault();
      const cmd = $("#termInput").value.trim();
      if (!cmd) return;
      $("#termInput").value = "";
      runCommand(cmd);
    });

    window.addEventListener("resize", () => {
      if (window.innerWidth > 1180) $("#app").classList.remove("inspector-open");
      if (window.innerWidth > 820) $("#app").classList.remove("sidebar-open");
    });
  }

  // -------------------------------------------------------------------- boot
  async function boot() {
    wire();
    try {
      const data = await api("/api/state");
      state.settings = data.settings || {};
      state.providers = data.providers || [];
      state.swarmRoles = data.swarm?.roles || state.swarmRoles;
      renderPortals(data.portals);
      renderSwarmModels();
      await loadSwarmSprites();
      renderSwarm();
      connectSwarmStream();
      state.cwd = data.cwd || "";
      setConnection(true, "connected");
      $("#modelChip").textContent = state.settings.model || "no model";
      $("#cwdChip").textContent = state.cwd.split("/").slice(-2).join("/");
      $("#cwdChip").title = state.cwd;
    } catch (err) {
      setConnection(false, "offline");
      toast(err.message, true);
    }
    await loadSessions();
    const latest = state.sessions[0];
    if (latest) await openSession(latest.id);
    else {
      await newSession(false);
      await loadSessions();
    }
    loadFiles(".");
    loadLogs();
    $("#prompt").focus();
  }

  boot();
})();
