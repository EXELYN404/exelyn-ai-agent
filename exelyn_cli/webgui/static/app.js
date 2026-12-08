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
    $("#viewTitle").textContent = { chat: "Chat", skills: "Skills", cron: "Automation", settings: "Settings" }[view];
    $("#app").classList.remove("sidebar-open");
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
    } else if (evt.type === "done") {
      $("#chatStatus").textContent = "";
      if (!pendingText && evt.text) {
        pendingText = evt.text;
        flushText(turn.text);
      }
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
      renderPortals(data.portals);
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
    const provider = state.providers.find((p) => p.id === $("#provider").value);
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

  function renderPortals(data) {
    const payload = data?.portals && !Array.isArray(data.portals) ? data.portals : data;
    state.portals = payload?.portals || [];
    state.activePortal = payload?.active || "";
    const list = $("#portalList");
    if (!list) return;
    list.innerHTML = "";
    for (const p of state.portals) {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "portal-item" + (p.id === state.activePortal ? " active" : "");
      const status = p.status === "coming_soon"
        ? '<span class="badge soon">Coming soon</span>'
        : '<span class="badge on">Available</span>';
      const login = p.logged_in ? '<span class="badge on">Logged in</span>' : "";
      row.innerHTML = `<span class="portal-name">${esc(p.label)}</span><span class="portal-meta">${status}${login}</span>`;
      row.addEventListener("click", () => selectPortal(p.id));
      list.appendChild(row);
    }
    const hint = $("#portalHint");
    if (hint) {
      const alternative = state.portals.find((p) => p.status === "available");
      hint.textContent = state.activePortal === "exelyn"
        ? `Exelyn Portal is coming soon. Choose ${alternative?.label || "another portal"} to sign in now, or run \`exelyn portal login\` in a terminal.`
        : "Sign in from a terminal with `exelyn portal login`. Switching portals keeps each login saved.";
    }
  }

  async function selectPortal(id) {
    try {
      const data = await api("/api/portal/select", { method: "POST", body: JSON.stringify({ id }) });
      renderPortals(data);
      const active = state.portals.find((p) => p.id === state.activePortal);
      toast(`Active portal: ${active?.label || id}`);
      if (active?.status === "coming_soon") {
        toast("This portal is coming soon. Choose another portal to sign in.", true);
      }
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
      tab.addEventListener("click", () => {
        $$(".tab").forEach((t) => t.classList.toggle("active", t === tab));
        $$(".panel").forEach((p) => p.classList.toggle("active", p.id === `panel-${tab.dataset.panel}`));
        if (tab.dataset.panel === "logs") loadLogs();
      })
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

    $("#portalRefresh")?.addEventListener("click", refreshPortals);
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
      renderPortals(data.portals);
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
