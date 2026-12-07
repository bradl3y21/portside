// Portside web shell — agent console, chats, models, settings, panels and mobile.

(() => {
  "use strict";

  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => [...document.querySelectorAll(sel)];

  // --------------------------------------------------------------- IPC
  let seq = 0;
  const waiting = new Map();

  function ipc(cmd, args = {}) {
    return new Promise((resolve, reject) => {
      if (!window.ipc) {
        reject(new Error("no ipc bridge"));
        return;
      }
      const id = ++seq;
      waiting.set(id, { resolve, reject });
      window.ipc.postMessage(JSON.stringify({ id, cmd, args }));
    });
  }

  window.__ps = {
    reply(id, ok, data) {
      const slot = waiting.get(id);
      if (!slot) return;
      waiting.delete(id);
      if (ok) slot.resolve(data);
      else slot.reject(new Error((data && data.error) || "command failed"));
    },
    event(name, data) {
      const handler = events[name];
      if (handler) handler(data);
    },
  };

  const state = {
    entries: [],
    models: [],
    hfHits: [],
    hfQuery: "",
    hfRepo: "",
    moveChat: null,
    missions: [],
    missionQueueRunning: false,
    reaProviders: [],
    reaEvidence: [],
    hfInfo: null,
    hfFiles: [],
    hfDownloading: false,
    hfProgress: null,
    projects: [],    project: "",
    projectName: "",
    chats: [],
    settings: {},
    generating: false,
    compacting: false,
    ready: false,
    vision: true,
    pending: null,
    web: false,
    code: false,
    mcp: false,
    think: false,
    plan: false,
    generating: false,
    firstToken: false,
    stopping: false,
    workspace: "",
    workspaceFiles: [],
    workspaceLoaded: false,
    workspaceError: false,
    context: null,
    chatId: "",
    selModel: "",
    modelName: "no model",
    dragging: false,
    panelTab: "browser",
    filesLoaded: false,
    filesLoading: false,
    files: [],
    previewPath: "",
    codeTabs: [],
    codeActive: "",
    codeContent: null,
    codeWrap: false,
    codeExpanded: {},
    codeFilter: "",
    codeFind: { query: "", ranges: [], index: 0 },
    codeQuickMatches: [],
    codeQuickIndex: 0,
    codeSideWidth: 252,
    codeWorkspaceKey: "",
    workspaceTruncated: false,
    downloads: false,
    handoff: false,
    commentRef: "",
    commentName: "",
    agents: [],
    agentId: "",
    team: [],
    teamChat: false,
    teamRun: null,
    customCommands: [],
    customAgents: [],
    currentAgent: "build",
    processes: [],
    processName: "",
    repeatBuffer: "",
    repeatTripped: false,
  };

  // --------------------------------------------------------------- tabs
  const labels = { chat: "Chat", code: "Code", team: "Team", voice: "Voice", models: "Models", settings: "Settings" };
  const tabs = $$(".tab");
  const pages = $$(".page");

  function activate(page) {
    for (const tab of tabs) {
      const on = tab.dataset.page === page;
      tab.classList.toggle("is-active", on);
      tab.setAttribute("aria-selected", on ? "true" : "false");
      tab.textContent = on ? `[ ${labels[tab.dataset.page]} ]` : `  ${labels[tab.dataset.page]}  `;
    }
    for (const p of pages) p.hidden = p.dataset.page !== page;
    if (page === "chat") {
      fitCat();
      if (!sidePanel.hidden && state.panelTab === "browser") showBrowser();
    } else {
      // The browser is a native child window, so hiding the Chat page does not
      // hide it. Keep it in the background; browser tools still run, and the
      // panel reappears when the user returns to Chat.
      hideBrowser();
    }
    if (page === "team") {
      renderTeamChat();
      renderTeamChrome();
      refreshTeam();
      if (!state.teamChat) teamGoal?.focus();
    }
    if (page === "models") refreshHfStatus();
    if (page === "settings") {
      refreshMissions();
      refreshReaProviders();
      refreshReaEvidence();
    }
    if (page === "code") window.__ps.codeActivate?.();
  }

  for (const tab of tabs) tab.addEventListener("click", () => activate(tab.dataset.page));

  function chatPageVisible() {
    const page = document.querySelector('.page[data-page="chat"]');
    return !!(page && !page.hidden);
  }

  // ------------------------------------------------------- split panel
  const PANEL_KEY = "portside.panelWidth";
  const sidePanel = $("#side-panel");
  const splitter = $("#splitter");
  const browserHost = $("#browser-host");
  const browserStatusEl = $("#browser-status-text");
  const browserStatusBox = $("#browser-status");
  const browserStop = $("#browser-stop");
  const browserDownloads = $("#browser-downloads");
  const browserHandoff = $("#browser-handoff");
  const browserComment = $("#browser-comment");
  const browserPages = $("#browser-pages");
  let browserReady = false;
  let browserFrame = 0;
  let panelDragging = false;

  function browserStatus(text) {
    if (browserStatusEl) browserStatusEl.textContent = text;
  }

  async function browserEnsure() {
    if (browserReady) return;
    try {
      await ipc("browser_ensure");
      browserReady = true;
    } catch (e) {
      browserStatus("browser unavailable: " + e.message);
    }
  }

  function browserBounds() {
    const chatPage = document.querySelector('.page[data-page="chat"]');
    if (!chatPage || chatPage.hidden || !sidePanel || sidePanel.hidden || state.panelTab !== "browser") {
      if (browserReady) ipc("browser_hide").catch(() => {});
      return;
    }
    cancelAnimationFrame(browserFrame);
    browserFrame = requestAnimationFrame(() => {
      const rect = browserHost.getBoundingClientRect();
      if (rect.width < 20 || rect.height < 20) return;
      ipc("browser_bounds", {
        x: rect.left,
        y: rect.top,
        width: rect.width,
        height: rect.height,
        scale: window.devicePixelRatio || 1,
      }).catch(() => {});
    });
  }

  async function showBrowser() {
    await browserEnsure();
    try {
      await ipc("browser_show");
    } catch (e) {
      browserStatus("browser unavailable: " + e.message);
    }
    browserBounds();
  }

  function hideBrowser() {
    if (browserReady) ipc("browser_hide").catch(() => {});
  }

  function suppressBrowser() {
    hideBrowser();
  }

  function restoreBrowser() {
    if (!sidePanel.hidden && state.panelTab === "browser") showBrowser();
  }

  function setPanelTab(tab) {
    state.panelTab = tab;
    for (const button of $$(".panel-tab")) {
      button.classList.toggle("is-active", button.dataset.panel === tab);
    }
    for (const view of $$(".panel-view")) {
      view.hidden = view.dataset.panel !== tab;
    }
    if (tab === "browser") {
      showBrowser().then(() => refreshBrowserTabs());
      refreshComments();
    } else {
      hideBrowser();
      if (tab === "files") loadPanelFiles();
      if (tab === "network") refreshNetwork();
      if (tab === "agents") refreshAgents();
      if (tab === "mobile") refreshMobile();
      if (tab === "processes") refreshProcesses();
    }
  }

  function openPanel(tab = "browser") {
    const chatPage = document.querySelector('.page[data-page="chat"]');
    if (chatPage && chatPage.hidden) {
      // Do not yank the user out of Team or another tab when a tool opens
      // the browser. Keep the browser alive in the background; it becomes
      // visible when the user returns to Chat.
      if (tab === "browser") {
        browserEnsure()
          .then(() => {
            browserBounds();
            browserStatus("browser is running in the Chat panel");
          })
          .catch(() => {});
      }
      return;
    }
    activate("chat");
    if (sidePanel.hidden) {
      sidePanel.hidden = false;
      splitter.hidden = false;
      const saved = Number(localStorage.getItem(PANEL_KEY)) || 0;
      if (saved > 0) sidePanel.style.setProperty("--panel-w", saved + "px");
    }
    setPanelTab(tab);
    setTimeout(browserBounds, 40);
  }

  function closePanel() {
    if (!sidePanel) return;
    sidePanel.hidden = true;
    splitter.hidden = true;
    ipc("browser_close").catch(() => {});
    browserReady = false;
    $("#browser-url").value = "";
    browserStatus("browser closed");
    renderBrowserTabs([]);
    const network = $("#network-list");
    if (network) network.textContent = "open a page, then refresh";
    const consoleList = $("#console-list");
    if (consoleList) consoleList.textContent = "no console messages";
  }

  function navigateBrowser(raw) {
    const url = String(raw || "").trim();
    if (!url) return;
    openPanel("browser");
    browserEnsure().then(() => {
      browserStatus("loading " + url + " ...");
      ipc("browser_navigate", { url }).catch((e) => browserStatus(e.message));
    });
  }

  function browserCommand(action, args = {}) {
    browserEnsure().then(() => ipc("browser_" + action, args)).catch((e) => browserStatus(e.message));
  }

  for (const button of $$(".panel-tab")) {
    button.addEventListener("click", () => setPanelTab(button.dataset.panel));
  }
  $("#panel-close")?.addEventListener("click", closePanel);
  $("#panel")?.addEventListener("click", () => openPanel(state.panelTab || "browser"));
  $("#splitter")?.addEventListener("pointerdown", (event) => {
    panelDragging = true;
    splitter.setPointerCapture(event.pointerId);
    document.body.classList.add("is-resizing");
  });
  addEventListener("pointermove", (event) => {
    if (!panelDragging) return;
    const box = $("#workspace").getBoundingClientRect();
    const width = Math.max(320, Math.min(box.right - event.clientX, box.width * 0.76));
    sidePanel.style.setProperty("--panel-w", width + "px");
    browserBounds();
  });
  addEventListener("pointerup", () => {
    if (!panelDragging) return;
    panelDragging = false;
    document.body.classList.remove("is-resizing");
    const width = parseInt(sidePanel.style.getPropertyValue("--panel-w"), 10);
    if (width > 0) localStorage.setItem(PANEL_KEY, String(width));
    browserBounds();
  });

  $("#browser-go")?.addEventListener("click", () => navigateBrowser($("#browser-url").value));
  $("#browser-url")?.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      navigateBrowser(event.target.value);
    }
  });
  $("#browser-back")?.addEventListener("click", () => browserCommand("back"));
  $("#browser-forward")?.addEventListener("click", () => browserCommand("forward"));
  $("#browser-reload")?.addEventListener("click", () => browserCommand("reload"));
  $("#browser-devtools")?.addEventListener("click", () => browserCommand("devtools"));
  $("#browser-shot")?.addEventListener("click", async () => {
    await browserEnsure();
    ipc("browser_shot")
      .then((d) => browserStatus("screenshot: " + (d.path || "saved")))
      .catch((e) => browserStatus(e.message));
  });
  browserStop?.addEventListener("click", () => {
    browserStatus("stopping...");
    ipc("stop").catch((e) => browserStatus(e.message));
  });
  browserHandoff?.addEventListener("click", () => {
    const on = !state.handoff;
    ipc("browser_handoff", { on, reason: on ? "user control" : "" })
      .then((data) => {
        applyHandoff(data.handoff, data.handoff_reason);
        if (!on) browserStatus("agent control");
      })
      .catch((e) => browserStatus(e.message));
  });
  browserDownloads?.addEventListener("click", () => {
    const on = !state.downloads;
    ipc("browser_downloads", { on })
      .then((data) => {
        state.downloads = !!data.on;
        browserDownloads.classList.toggle("is-on", state.downloads);
        browserStatus(state.downloads ? "downloads allowed" : "downloads blocked");
      })
      .catch((e) => browserStatus(e.message));
  });

  function applyHandoff(on, reason) {
    state.handoff = !!on;
    if (browserHandoff) {
      browserHandoff.textContent = state.handoff ? "resume" : "hand";
      browserHandoff.classList.toggle("is-on", state.handoff);
    }
    if (state.handoff) {
      browserStatus("user control: " + (reason || "login/2FA"));
    }
  }

  function renderComments(list) {
    const items = Array.isArray(list) ? list : [];
    const summary = $("#browser-comments-summary");
    if (summary) summary.textContent = `comments (${items.length})`;
    const box = $("#browser-comments-list");
    if (!box) return;
    box.replaceChildren();
    for (const item of items) {
      const row = document.createElement("div");
      row.className = "comment-row";
      row.textContent = `[${item.reference || "?"}] ${item.note}${item.name ? " — " + item.name : ""}`;
      box.append(row);
    }
  }

  function openComment(ref, name) {
    state.commentRef = ref || "";
    state.commentName = name || "";
    $("#comment-target").textContent = name || ref || "page element";
    $("#comment-text").value = "";
    $("#comment-panel").hidden = false;
    $("#comment-text").focus();
  }

  function closeComment() {
    $("#comment-panel").hidden = true;
    state.commentRef = "";
    state.commentName = "";
  }

  async function refreshComments() {
    try {
      const data = await ipc("browser_comments");
      renderComments(data.comments);
    } catch (e) {}
  }

  function renderBrowserTabs(tabs) {
    if (!browserPages) return;
    browserPages.replaceChildren();
    for (const tab of tabs || []) {
      const wrap = document.createElement("div");
      wrap.className = "browser-page" + (tab.active ? " is-active" : "");
      const label = document.createElement("button");
      label.className = "browser-page-label";
      label.textContent = tab.title || tab.url || "new tab";
      label.title = tab.url || "";
      label.addEventListener("click", () => selectBrowserTab(tab.id));
      const close = document.createElement("button");
      close.className = "browser-page-close";
      close.textContent = "×";
      close.title = "Close tab";
      close.addEventListener("click", (event) => {
        event.stopPropagation();
        closeBrowserTab(tab.id);
      });
      wrap.append(label, close);
      browserPages.append(wrap);
    }
    const add = document.createElement("button");
    add.className = "browser-page-add";
    add.textContent = "+";
    add.title = "New tab";
    add.addEventListener("click", newBrowserTab);
    browserPages.append(add);
  }

  function applyTabData(data) {
    if (!data) return;
    if (data.tabs) renderBrowserTabs(data.tabs);
    if (typeof data.url === "string") $("#browser-url").value = data.url;
    if (typeof data.title === "string") {
      browserStatus(
        [data.title, data.url].filter(Boolean).join("  ·  ") || "browser ready",
      );
    }
    browserBounds();
  }

  function selectBrowserTab(id) {
    ipc("browser_select_tab", { id })
      .then(applyTabData)
      .catch((e) => browserStatus(e.message));
  }

  function closeBrowserTab(id) {
    ipc("browser_close_tab", { id })
      .then((data) => {
        applyTabData(data);
        if (!(data.tabs || []).length) browserStatus("no tabs");
      })
      .catch((e) => browserStatus(e.message));
  }

  function newBrowserTab() {
    ipc("browser_new_tab", { url: "" })
      .then((data) => {
        applyTabData(data);
        $("#browser-url").focus();
      })
      .catch((e) => browserStatus(e.message));
  }

  async function refreshBrowserTabs() {
    try {
      const data = await ipc("browser_tabs");
      applyTabData(data);
    } catch (e) {}
  }

  browserComment?.addEventListener("click", () => {
    browserEnsure()
      .then(() => ipc("browser_comment_mode"))
      .then(() => {
        browserComment.classList.add("is-on");
        browserStatus("click an element to comment");
      })
      .catch((e) => browserStatus(e.message));
  });
  $("#comment-cancel")?.addEventListener("click", closeComment);
  $("#comment-save")?.addEventListener("click", () => {
    const note = $("#comment-text").value.trim();
    if (!note) return;
    ipc("browser_comment", {
      ref: state.commentRef,
      name: state.commentName,
      note,
    })
      .then(() => {
        closeComment();
        browserStatus("comment saved");
      })
      .catch((e) => browserStatus(e.message));
  });
  $("#comment-text")?.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      $("#comment-save").click();
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeComment();
    }
  });

  new ResizeObserver(() => browserBounds()).observe(browserHost);
  addEventListener("resize", () => browserBounds());

  async function loadPanelFiles(force = false) {
    if (!sidePanel || state.filesLoading || (state.filesLoaded && !force)) return;
    state.filesLoading = true;
    try {
      const data = await ipc("workspace_files");
      state.files = data.files || [];
      state.filesLoaded = true;
      renderPanelFiles();
    } catch (e) {
      $("#files-list").textContent = "no workspace: " + e.message;
    } finally {
      state.filesLoading = false;
    }
  }

  function renderPanelFiles() {
    const list = $("#files-list");
    if (!list) return;
    const query = ($("#files-search").value || "").trim().toLowerCase();
    const files = state.files
      .filter((file) => !query || file.toLowerCase().includes(query))
      .slice(0, 400);
    list.replaceChildren();
    if (!files.length) {
      list.textContent = state.filesLoaded ? "no matching files" : "loading workspace files...";
      return;
    }
    for (const file of files) {
      const row = document.createElement("button");
      row.className = "file-row";
      row.textContent = file;
      row.title = file;
      row.addEventListener("click", () => previewPanelFile(file));
      list.append(row);
    }
  }

  async function previewPanelFile(path) {
    const box = $("#file-preview");
    box.hidden = false;
    $("#file-preview-name").textContent = path;
    $("#file-preview-text").textContent = "loading...";
    try {
      const data = await ipc("workspace_read", { path });
      state.previewPath = data.path || path;
      $("#file-preview-name").textContent = data.path || path;
      $("#file-preview-text").textContent =
        data.content + (data.truncated ? "\n... (truncated)" : "");
    } catch (e) {
      $("#file-preview-text").textContent = "read failed: " + e.message;
    }
  }

  $("#files-search")?.addEventListener("input", renderPanelFiles);
  $("#file-preview-close")?.addEventListener("click", () => {
    $("#file-preview").hidden = true;
    state.previewPath = "";
  });
  $("#file-preview-insert")?.addEventListener("click", () => {
    if (!state.previewPath) return;
    const draft = $("#draft");
    draft.value = (draft.value ? draft.value.replace(/\s*$/, " ") : "") + "@" + state.previewPath + " ";
    draft.focus();
  });

  function refreshNetwork() {
    const list = $("#network-list");
    if (list) list.textContent = "refreshing...";
    ipc("browser_console")
      .then((data) => {
        const consoleList = $("#console-list");
        if (consoleList) {
          consoleList.textContent = (data.lines || []).join("\n") || "no console messages";
        }
      })
      .catch(() => {});
    ipc("browser_network").catch((e) => {
      if (list) list.textContent = e.message;
    });
  }

  $("#network-refresh")?.addEventListener("click", refreshNetwork);
  $("#network-clear")?.addEventListener("click", () => {
    ipc("browser_console_clear")
      .then(() => {
        $("#console-list").textContent = "no console messages";
        $("#network-list").textContent = "open a page, then refresh";
      })
      .catch(() => {});
  });

  // ------------------------------------------------------------- subagents
  function selectedAgent() {
    return state.agents.find((a) => a.id === state.agentId) || null;
  }

  function updateAgentButtons() {
    const a = selectedAgent();
    for (const [id, key] of [
      ["#agent-cancel", "can_cancel"],
      ["#agent-diff", "can_diff"],
      ["#agent-apply", "can_apply"],
      ["#agent-remove", "can_remove"],
    ]) {
      const button = $(id);
      if (button) button.disabled = !(a && a[key]);
    }
  }

  function renderAgents() {
    const list = $("#agents-list");
    if (!list) return;
    const count = $("#agents-count");
    if (count) count.textContent = `${state.agents.length} subagent(s)`;
    list.replaceChildren();
    if (!state.agents.length) {
      const empty = document.createElement("div");
      empty.className = "file-row";
      empty.textContent = "no subagents in this chat";
      list.append(empty);
    }
    for (const a of state.agents) {
      const row = document.createElement("button");
      row.className = "file-row" + (a.id === state.agentId ? " is-active" : "");
      const age = a.age ? `${a.age}s` : "";
      row.textContent = `${a.status} · ${a.agent} · ${a.description} ${age}`;
      row.title = a.prompt || a.description;
      row.addEventListener("click", () => selectAgent(a.id));
      list.append(row);
    }
    updateAgentButtons();
  }

  function renderAgentTranscript(data, agent) {
    const body = $("#agent-body");
    if (!body) return;
    const title = $("#agent-title");
    if (title) title.textContent = `${agent ? agent.agent : "subagent"} · ${data.status || ""}`;
    let text = "";
    if (data.worktree) text += `worktree: ${data.worktree}\n`;
    text += `\n${data.report || "(no report yet)"}\n\n--- transcript ---\n`;
    for (const m of data.messages || []) {
      const role = m.subagent ? "subagent" : m.role;
      text += `\n[${role}]\n${m.content || ""}\n`;
      if (m.reasoning) text += `(reasoning) ${m.reasoning}\n`;
    }
    body.textContent = text;
  }

  function selectAgent(id) {
    state.agentId = id;
    state.agentView = "transcript";
    renderAgents();
    const a = selectedAgent();
    ipc("subagent_transcript", { id })
      .then((data) => renderAgentTranscript(data, a))
      .catch(showError);
  }

  function refreshAgents() {
    return ipc("subagents")
      .then((data) => {
        state.agents = data.children || [];
        renderAgents();
        if (state.agentId && state.agentView === "transcript") {
          const a = selectedAgent();
          if (a) {
            ipc("subagent_transcript", { id: state.agentId })
              .then((t) => renderAgentTranscript(t, a))
              .catch(() => {});
          }
        }
      })
      .catch(() => {});
  }

  $("#agents-refresh")?.addEventListener("click", refreshAgents);

  // ------------------------------------------------------------- team page
  const teamList = $("#team-list");
  const teamBody = $("#team-body");
  const teamTitle = $("#team-title");
  const teamCount = $("#team-count");
  const teamBoard = $("#team-board");
  const teamBoardList = $("#team-board-list");
  const teamBoardCount = $("#team-board-count");
  const teamChatEl = $("#team-chat");
  const teamDraft = $("#team-draft");
  const teamSend = $("#team-send");
  const teamStop = $("#team-stop");
  const teamGoal = $("#team-goal");
  const teamPreset = $("#team-preset");
  const teamStart = $("#team-start");
  const teamStartBtn = $("#team-start-btn");
  const teamStatus = $("#team-status");
  const teamComposer = document.querySelector(".team-composer");
  const teamRun = $("#team-run");
  const teamRunStatus = $("#team-run-status");
  const teamRunProgress = $("#team-run-progress");
  const teamRunTask = $("#team-run-task");
  const teamRunGate = $("#team-run-gate");
  const teamSummary = $("#team-summary");
  const teamSummaryBody = $("#team-summary-body");
  const teamSummaryStatus = $("#team-summary-status");
  const teamConflict = $("#team-conflict");
  const teamConflictBody = $("#team-conflict-body");
  const teamConflictStatus = $("#team-conflict-status");
  const teamConflictFiles = $("#team-conflict-files");
  const teamPause = $("#team-pause");
  const teamResume = $("#team-resume");
  const teamTasks = $("#team-tasks");
  const teamTaskList = $("#team-task-list");
  const teamTaskCount = $("#team-task-count");
  const teamCenter = $("#team-center");
  const teamCenterEmblem = $("#team-center-emblem");
  const teamStage = $("#team-stage");
  const teamStageToggle = $("#team-stage-toggle");
  const teamStageSummary = $("#team-stage-summary");
  const teamStageStrip = $("#team-stage-strip");
  const teamStageCards = $("#team-stage-cards");
  const teamStageEvents = $("#team-stage-events");
  const teamStageTrace = $("#team-stage-trace");
  const teamHeatmap = $("#team-heatmap");
  const teamHeatCount = $("#team-heat-count");
  const teamShotSection = $("#team-shot-section");
  const teamScreenshotWall = $("#team-screenshot-wall");
  const teamShotCount = $("#team-shot-count");
  const teamGateConsole = $("#team-gate-console-details");
  const teamGateConsoleBody = $("#team-gate-console");
  const teamFileDiff = $("#team-file-diff");
  const teamFileDiffTitle = $("#team-file-diff-title");
  const teamFileDiffBody = $("#team-file-diff-body");
  const teamReplay = $("#team-replay");
  const teamReplayPlay = $("#team-replay-play");
  const teamReplayRange = $("#team-replay-range");
  const teamReplayTime = $("#team-replay-time");
  const teamReplayDetail = $("#team-replay-detail");
  const teamDrawer = $("#team-drawer");
  const teamDrawerTitle = $("#team-drawer-title");
  const teamDrawerPrompt = $("#team-drawer-prompt");
  const teamDrawerReport = $("#team-drawer-report");
  const teamDrawerTools = $("#team-drawer-tools");
  const teamDrawerDiff = $("#team-drawer-diff");
  const teamDrawerGate = $("#team-drawer-gate");
  const teamDrawerEvidence = $("#team-drawer-evidence");
  const teamDrawerShots = $("#team-drawer-shots");
  const teamWorkbench = $("#team-workbench");
  const teamWbMetrics = $("#team-wb-metrics");
  const teamWbEvents = $("#team-wb-events");
  const teamWbArtifacts = $("#team-wb-artifacts");
  const teamWbVerdicts = $("#team-wb-verdicts");
  const teamWbCosts = $("#team-wb-costs");
  const teamWbGates = $("#team-wb-gates");
  const teamWbDiff = $("#team-wb-diff");
  const teamWbShots = $("#team-wb-screenshots");
  let teamMemberId = "";
  let teamSignature = "";
  let teamRefreshTimer = 0;
  let teamActivity = [];
  let teamScreenshots = [];
  let teamStageHidden = false;
  let teamStageTraceOpen = false;
  let teamDrawerTask = "";
  let teamTimeline = [];
  let teamTimelineRun = "";
  let teamReplayIndex = -1;
  let teamReplayTimer = 0;
  let teamScreenshotSignature = "";
  const teamScreenshotCache = new Map();
  const teamShotPending = new Set();
  let teamWorkbenchOpen = false;
  let teamWorkbenchData = null;
  let teamWbReplayTimer = 0;
  let teamWbCursor = -1;

  const TEAM_EMBLEM = [
    "%::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::=#@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                               ..:::..                                                                                                                              .*@",
    "%                                                                                                                                   .-=+*%@@@%###****#%%@@%#***+                                                                                                                     .*@",
    "%                                                                                                                             .*%@@@%*-.                   ..:%%                                                                                                                     .*@",
    "%                                                                                                                         :+%@#+:                            :%%                                                                                                                     .*@",
    "%                                                                                                                     .*%@%=.                                :%%                                                                                                                     .*@",
    "%                                                                                                                 :*@@%+.                                    :%*                                                                                                                     .*@",
    "%                                                                                                                :@#.                                        =@+                                                                                                                     .*@",
    "%                                                                                                                 #%:                                        +@-                                                                                                                     .*@",
    "%                                                                                                                 +@-                                        *@.                                                                                                                     .*@",
    "%                                                                                                                 =@=                                       .#%                                                                                                                      .*@",
    "%                                                                                                                 :@+                                       :#*                                                                                                                      .*@",
    "%                                                                                                                 :%*.                                      -%+                                                                                                                      .*@",
    "%                                                                                                                 -#=-=-.                                   =@=                                                                                                                      .*@",
    "%                                                                                                                 :#-     :=+=.                             +@-                                                                                                                      .*@",
    "%                                                                                                                 .*+.          :---::.                    .*@:                                                                                                                      .*@",
    "%                                                                                                                  =@*-.               .:==-.              .#%.                                                                                                                      .*@",
    "%                                                                                                                   **. .=**+=-:             .:==-:..      :#%.                                                                                                                      .*@",
    "%                                                                                                                   =%.        .:=**=:              .:-+=: :%#                                                                                                                       .*@",
    "%                                                                                                                   -%-               .=**=:.             :*@*                                                                                                                       .*@",
    "%                                                                                                                   .#=                    ..-+*+-.        .##                                                                                                                       .*@",
    "%                                                                                                                    #%.                          .=*+-..  :%%.                                                                                                                      .*@",
    "%                                                                                                                   :%*+=                              .-*-.##.                                                                                                                      .*@",
    "%                                                                                                                   .#@. .=-           ....              .+#@+                                                                                                                       .*@",
    "%                          -=========================================================================================%@*    .--..=#@#=:.    ..:-=.    .:==#@@*===========================================================================================-                           .*@",
    "%                          :#%-:::::::::----------------------------------------------------------------------------=%@*        =%+             -%@#=.    .+@+-----------------------------------------------------------------------------------------%@.                           .*@",
    "%                           .*@-.%@@@@@@@@@@@@+     .*@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#:         :==--=++==:.            =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%.     -@@@@@@@@@@@@@=:%#                             .*@",
    "%                             +@+ *@@@@@@@@@@@@#      =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%-**:                             .:#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*      +@@@@@@@@@@@@%:-%=                              .*@",
    "%                              -@#.=@@@@@@@@@@@@%:     :@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#:-==:.                            :%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=     .*@@@@@@@@@@@@#.=%-                               .*@",
    "%                               .%%:-%@@@@@@@@@@@@=     .#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@-                .             .=*+:-%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%-     :#@@@@@@@@@@@@+.*#:                                .*@",
    "%                                 *%=:%@@@@@@@@@@@@+.    .+@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@-       .:-+##+:         .:=+*+.    .#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#:     -@@@@@@@@@@@@@-.%*.                                 .*@",
    "%                                  =@+.#@@@@@@@@@@@@#.     =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@ .=**+==**-.        .=*+:.     .-+: :#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*.     =@@@@@@@@@@@@%.-@+                                   .*@",
    "%                                   -%# =@@@@@@@@@@@@%:     -%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@. .-+=        .:=+:   -*=:.       -#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=     .#@@@@@@@@@@@@*.+@-                                    .*@",
    "%                                    .#@::%@@@@@@@@@@@@=     .#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*:.       :+*-.          .+#+.      .*@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@:     :%@@@@@@@@@@@@+.##.                                     .*@",
    "%                                      *@=:#@@@@@@@@@@@@*      *@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@+      .:+%+..=#+-:....:=+:     :+-.   -%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#.     =%@@@@@@@@@@@%-:%*                                       .*@",
    "%                                       -@*.+@@@@@@@@@@@@%:     -@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*.   -**#*         .:+@=            .:=--=:@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@+.    .+@@@@@@@@@@@@%:-%=                                        .*@",
    "%                                        :%#.=@@@@@@@@@@@@%-     .%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@+  -=      :*:         ..              =#:  *@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=     .#@@@@@@@@@@@@* +%-                                         .*@",
    "%                                         .#%-:@@@@@@@@@@@@@=     .*@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#--:           :*-                     .+-     -%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%-     :%@@@@@@@@@@@@=.##.                                          .*@",
    "%                                           +@= %@@@@@@@@@@@@*.     +@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*               :*.                   +:       -@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%.     =@@@@@@@@@@@@%::@*                                            .*@",
    "%                                            =@* +@@@@@@@@@@@@#.     =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=                :*:                :+-       :#@%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@+     .*@@@@@@@@@@@@#:=@=                                             .*@",
    "%                                             :@%.-@@@@@@@@@@@@@:     :@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*   .:.           .*=        =+    :*:       :%%: =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@-     :#@@@@@@@@@@@@*.+%:                                              .*@",
    "%                                               #@-:%@@@@@@@@@@@@+      #@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#-*%##%@@@*.       .**.     :%+.  :*-       :+=.   .*@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%:     -%@@@@@@@@@@@@=.##.                                               .*@",
    "%                                                +@+.#@@@@@@@@@@@@#.     =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%#*+++++*#@@@*==--:.=@@#:   :%%: :#-       .+-       =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@#.    .=@@@@@@@@@@@@@::%+                                                 .*@",
    "%                                                 -@*.*@@@@@@@@@@@@#:     -%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=                           ..::=#:       .+=     .-*##%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@+     .*@@@@@@@@@@@@# =@=                                                  .*@",
    "%                                                  :%%.-@@@@@@@@@@@@%-     :#@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*.                             .-:        +*  .:=-:      =@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@-     .%@@@@@@@@@@@@+.*@:                                                   .*@",
    "%                                                   .#@-.%@@@@@@@@@@@@+     .*@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%*+=---=++***+++++=-:::......  --      ..-#%+%-    =@=.    -%@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@%.     -@@@@@@@@@@@@@=:##                                                     .*@",
    "%                                                     +@+.*@@@@@@@@@@@@#      =@@@@@@@@@@@@@@@@@@@@@@@@@@@@=-*+==+=.      .#=...-%@@@@@@@=      =*==-.-%-.     .%@#-:::+@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@*      +@@@@@@@@@@@@%:-%+                                                      .*@",
    "%                                                      -@#.+@@@@@@@@@@@@@:     :@@@@@@@@@@@@@@@@@@@@@@@@@@@%=      -=.    .+:  +@@%#=.-*      +#.    =#+         -%+.  :@@@@@@@@@@@@@@@@@@@@@@@@@@@@@=     .*@@@@@@@@@@@@#.=%-                                                       .*@",
    "%                                                       .%%:-%@@@@@@@@@@@@=     .#@@@@@@@@@@@@@@@@@@@@@@@@@#:        =+  .++-++=:   :+:      +#:       :#.         :++.*@@@@@@@@@@@@@@@@@@@@@@@@@@@%-     :%@@@@@@@@@@@@+.*%:                                                        .*@",
    "%                                                         *@-:%@@@@@@@@@@@@*.    .+@@@@@@@@@@@@@@@@@@@@@@@@@+         =*.%#:      .+=.=+-=#@@@.         -%:      .:. +*%@@@@@@@@@@@@@@@@@@@@@@@@@@#:     -@@@@@@@@@@@@@-.%#.                                                         .*@",
    "%                                                          =@+.#@@@@@@@@@@@@#:     =@@@@@@@@@@@@@@@@@@@@@@@@*.         .#%   :++=--*%+-:::   +=          -#:  :*:  .-%+%@@@@@@@@@@@@@@@@@@@@@@@@@*.     *@@@@@@@@@@@@%:-@+                                                           .*@",
    "%                                                           -@# =@@@@@@@@@@@@@:     -%@@@@@@@@@@@@@@@@@@@@@@@-          *% .+-     :+.        ##          :#*#=     :*.+@@@@@@@@@@@@@@@@@@@@@@@@+     .%@@@@@@@@@@@@*.+@-                                                            .*@",
    "%                                                            :%@::%@@@@@@@@@@@@+     .#@@@@@@@@@@@@@@@@@@@@@@%.         =#.=-       =:        :@%:         .*#:.  :+%-.@@@@@@@@@@@@@@@@@@@@@@@@-     -%@@@@@@@@@@@@+.#%.                                                             .*@",
    "%                                                              #@=.#@@@@@@@@@@@@#      *@@@@@@@@@@@@@@@@@@@@@@-         %@@@*=*%%*++#@=        =@%.         .**+@+-.  +@@@@@@@@@@@@@@@@@@@@@@#.     =@@@@@@@@@@@@@-:%*                                                               .*@",
    "%                                                               =@*.*@@@@@@@@@@@@%:     -@@@@@@@@@@@@@@@@@@@@@- :-::::-@#+=-.         :%        +@+   .=****+=+ :#=+#@@@@@@@@@@@@@@@@@@@@@@@*.    .*@@@@@@@@@@@@%:-%+                                                                .*@",
    "%                                                                :@#:=@@@@@@@@@@@@%-     :%@@@@@@@@@@@@@@@@@@%-*.     =+              -#         =%= :+.     -= .%@@@@@@@@@@@@@@@@@@@@@@@@@+     .#@@@@@@@@@@@@* +%-                                                                 .*@",
    "%                                                                 .#%:-%@@@@@@@@@@@@+.    .*@@@@@@@@@@@@@@@@@@@+     -+          .-*#*+%.         :*-*:      =- .@@@@@@@@@@@@@@@@@@@@@@@@%-     :@@@@@@@@@@@@@=.#%:                                                                  .*@",
    "%                                                                   *@= #@@@@@@@@@@@@*.    .+@@@@@@@@@@@@@@@@@@@+    =:       .*%+.    +*  .-*#*#*=+##+#*--+#-  +@@@@@@@@@@@@@@@@@@@@@@@%.     +@@@@@@@@@@@@%-:@#                                                                    .*@",
    "%                                                                    =@* +@@@@@@@@@@@@%.     =@@@@@@@@@@@@@@@@@@@@%=-=+     :##.       .#.=+.     :+. ==..     .@@@@@@@@@@@@@@@@@@@@@@@*     .*@@@@@@@@@@@@#:=@=                                                                     .*@",
    "%                                                                     :@%.-@@@@@@@@@@@@@-     :%@@@@@@@@@@@@@@@@@@@@@@%++*##+#:         +@+       =*.  %@-     #@@@@@@@@@@@@@@@@@@@@@@-     :#@@@@@@@@@@@@*.*%:                                                                      .*@",
    "%                                                                       %@-:%@@@@@@@@@@@@*      #@@@@@@@@@@@@@@@@@@@@%:   :- +:  .-+=-. :++#=:.:=+-*-  :-     *@@@@@@@@@@@@@@@@@@@@@%:     -%@@@@@@@@@@@@=.##.                                                                       .*@",
    "%                                                                        +@+:#@@@@@@@@@@@@#.     =@@@@@@@@@@@@@@@@@@@-    := +=:=.    .*#..-:..:=#@@*.       =@@@@@@@@@@@@@@@@@@@@@#:     +@@@@@@@@@@@@@::%*                                                                         .*@",
    "%                                                                         =@*.*@@@@@@@@@@@@#:     -%@@@@@@@@@@@@@@@@=     -+. :%:     -%   +@@@@@@@@@+.     -%@@@@@@@@@@@@@@@@@@@@*      *@@@@@@@@@@@@# =@+                                                                          .*@",
    "%                                                                          :%%.-@@@@@@@@@@@@%-     :#@@@@@@@@@@@@@@+     :+..   -##*#%-   :#@@@@@@@@@@%:    .=@@@@@@@@@@@@@@@@@@@=     .%@@@@@@@@@@@@+.*@-                                                                           .*@",
    "%                                                                           .#@:.%@@@@@@@@@@@@+     .*@@@@@@@@@@@@+     .@%-..   :@@%:    =@@@@@@@@@@+ +*      +@@@@@@@@@@@@@@@@.     =@@@@@@@@@@@@@=.%%                                                                             .*@",
    "%                                                                             *@+.*@@@@@@@@@@@@#.     +@@@@@@@@@@+     +@@@#:    .*@+.   .+@@@@@@@@@#.  .+=      =%@@@@@@@@@@@#.    .+@@@@@@@@@@@@%:-%+                                                                              .*@",
    "%                                                                              -@#.=@@@@@@@@@@@@@:     :@@@@@@@@=    :%@@@@@*.    -%-    .*@@@@@@@@%-    :@%-      =%@@@@@@@@+     .#@@@@@@@@@@@@#.=@-                                                                               .*@",
    "%                                                                               .%%:-%@@@@@@@@@@@@=     .#@@@@@-   .*@@@@@@@@+.   .+:   ..+@@@@@@@@+     #@@@#:      =%@@@@%-     :%@@@@@@@@@@@@+.*%:                                                                                .*@",
    "%                                                                                .*@-:%@@@@@@@@@@@@+.    .*@@%:  .*@@@@@@@@@@@:   .=.  :- +@@@@@@@#.    *@@@@@@%:      :%@%:     -@@@@@@@@@@@@@-.%#.                                                                                 .*@",
    "%                                                                                  +@+.#@@@@@@@@@@@@#:     =*.  +@@@@@@@@@@@@@=   :=   #= +@@@@@@%-    -@@@@@@@@@%=.            *@@@@@@@@@@@@%:-@*                                                                                   .*@",
    "%                                                                                   =%# =@@@@@@@@@@@@%:   .:  =@@@@@@@@@@@@@@@+   :-  -@=.*@@@@@@*    .@@@@@@@@@@@@@+.        .%@@@@@@@@@@@@*.+@-                                                                                    .*@",
    "%                                                                                    :%@::%@@@@@@@@@@@@= .- :+%@@@@@@@@@@@@@@@#   .:  -@=.#@@@@@@.    #@@@@@@@@@@@@@@@*.      :#@@@@@@@@@@@+.#%.                                                                                     .*@",
    "%                                                                                      #@=.#@@@@@@@@@@@%-. ::  +@@@@@@@@@@@@@@%   ..   +=.%@@@@@+    +@@@@@@@@@@@@@@@#:=#:      .=%@@@@@@%-:%*.                                                                                      .*@",
    "%                                                                                       +@*.*@@@@@@@@#:   -.    -@@@@@@@@@@@@@@.       -=:@@@@@@.   :%@@@@@@@@@@@@@@+.   -#-       -#@@@%.-@+                                                                                        .*@",
    "%                                                                                        -@#:=@@@@@*:   :%%-     :%@@@@@@@@@@@@:       +.=@@@@@+   .*@@@@@@@@@@@@@@=     .#@%=       :** +%=                                                                                         .*@",
    "%                                                                                         :#%::@@*.    +@@@@+     .*@@@@@@@@@@@:    :: # .%@@@@.   =@@@@@@@@@@@@@%-     :@@@@@@+        +%:                                                                                          .*@",
    "%                                                                                          .*@=..    .#@@@@@@*.    .+@@@@@@@@@@.   .*%-+  =@@@*   :#@@@@@@@@@@@@%.     =@@@@@@@@@*.                                                                                                  .*@",
    "%                                                                                            :.     -%@@@@@@@@%.     =@@@@@@@@%    -%@@.  .*@@:  .+@@@@@@@@@@@@*      *@@@@@@@@@@@@#.                                                                                                .*@",
    "%                                                                                                  =@@@@@@@@@@@@-     :%@@@@@@*   .+@@+    -%*.  :@@@@@@@@@@@@-     :#@@@@@@@@@@@@*:#*.                                                                                              .*@",
    "%                                                                                                  :%@@@@@@@@@@@@*      #@@@@@=   :#@%.    .+-   #@@@@@@@@@@%:     -%@@@@@@@@@@@@=.#%:                                                                                               .*@",
    "%                                                                                                -@+:#@@@@@@@@@@@@#.     =@@@@:   -@@= ++       =@@@@@@@@@@*.    .=@@@@@@@@@@@@@::%*.                                                                                                .*@",
    "%                                                                                                 =@*.+@@@@@@@@@@@@%:     -%@%.  .*@#..@@.     .@@@@@@@@@@+      *@@@@@@@@@@@@# =@+                                                                                                  .*@",
    "%                                                                                                  -%#.-@@@@@@@@@@@@%-     :#+.  :@%- +@@+     *@@@@@@@@@-     .%@@@@@@@@@@@@+.*@-                                                                                                   .*@",
    "%                                                                                                   .#@:.%@@@@@@@@@@@@+     ..   #@+ :%@@%:    %@@@@@@@%.     -@@@@@@@@@@@@%-:%%.                                                                                                    .*@",
    "%                                                                                                     *@+.*@@@@@@@@@@@@#        -@#. *@@@@+    +@@@@@@*      +@@@@@@@@@@@@%:-%*                                                                                                      .*@",
    "%                                                                                                      =@#.+@@@@@@@@@@@@%:      %%- =@@@@%:    .@@@@@=     .*@@@@@@@@@@@@#.=@=                                                                                                       .*@",
    "%                                                                                                       :%%:-%@@@@@@@@@@@@=    : : :#@@@@*      *@@%-     :#@@@@@@@@@@@@+.*%-                                                                                                        .*@",
    "%                                                                                                        .#%-:%@@@@@@@@@@@@=  -   .*@@@@@:      :@#:     -@@@@@@@@@@@@@-.%#.                                                                                                         .*@",
    "%                                                                                                          +@+ #@@@@@@@@@@#. ::    =@@@@*        +      =@@@@@@@@@@@@%.:@*                                                                                                           .*@",
    "%                                                                                                           =@#.=@@@@@@@@%- .+.     -%@@.   :.   ::   .#@@@@@@@@@@@@*.+@=                                                                                                            .*@",
    "%                                                                                                            :%@.:@@@@@@@+  =:       .#*=   *=   :-  :%@@@@@@@@@@@@+.#@.                                                                                                             .*@",
    "%                                                                                                             .#@=:#@@@@%  .. .#*      -.  :%%.  :-:=%@@@@@@@@@@@%-:##.                                                                                                              .*@",
    "%                                                                                                               +@*.*@@@.    :%@@%.    =   =++-  .=%@@@@@@@@@@@@%.-@+                                                                                                                .*@",
    "%                                                                                                                -@#:=@-    =@@@@@%-  ::  .. .*   -+@@@@@@@@@@@* +@=                                                                                                                 .*@",
    "%                                                                                                                 :%%:.   .+@@@@@@@@= -       +:  .=%@@@@@@@@@= #%:                                                                                                                  .*@",
    "%                                                                                                                  .*%.  .+@@@@@@@@@@*:       .#    +@@@@@@@%-:@%.                                                                                                                   .*@",
    "%                                                                                                                    .   =@@@@@@@@@@%+.       *@-   :%@@@@@#:=@+                                                                                                                     .*@",
    "%                                                                                                                       +.-@@@@@@@@@#=      .#@@%.   =@@@@*.+@-                                                                                                                      .*@",
    "%                                                                                                                       %@-:%@@@@@@@#:     -%@@@@+    *@@=.#%:                                                                                                                       .*@",
    "%                                                                                                                        *@+.#@@@@@%*.   -@@@@@@@%:   .%.:%*.                                                                                                                        .*@",
    "%                                                                                                                         =@*.+@@@@%+.   *@@@@@@@@*     =@+                                                                                                                          .*@",
    "%                                                                                                                          -%%.-@@@%=.  .%@@@@@@@@%-    .-                                                                                                                           .*@",
    "%                                                                                                                           :#@-.%@@=   .@@@@@@@@@@*.                                                                                                                                .*@",
    "%                                                                                                                             #@+ *@=   -@@@@@@@@@%*=                                                                                                                                .*@",
    "%                                                                                                                              +@#:=:   +@@@@@@@@#.=%:                                                                                                                               .*@",
    "%                                                                                                                               :@%+:   #@@@@@@@+.*%-                                                                                                                                .*@",
    "%                                                                                                                                .#*.   %@@@@@@-.%%:                                                                                                                                 .*@",
    "%                                                                                                                                  :   .@@@@@%.-@#                                                                                                                                   .*@",
    "%                                                                                                                                       =@@@*.+@+                                                                                                                                    .*@",
    "%                                                                                                                                      -::%+:#@:                                                                                                                                     .*@",
    "%                                                                                                                                      +@= -%#.                                                                                                                                      .*@",
    "%                                                                                                                                       *@@@*                                                                                                                                        .*@",
    "%                                                                                                                                        -%=                                                                                                                                         .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "%                                                                                                                                                                                                                                                                                    .*@",
    "@%%##################################################################################################################################################################################################################################################################################%%@"
  ].join("\n");

  function teamMember(id) {
    return (state.team || []).find((member) => member.id === id) || null;
  }

  function shortDuration(secs) {
    const value = Math.max(0, Math.round(secs || 0));
    if (value < 60) return `${value}s`;
    if (value < 3600) return `${Math.floor(value / 60)}m ${value % 60}s`;
    return `${Math.floor(value / 3600)}h ${Math.floor((value % 3600) / 60)}m`;
  }

  function teamMemberForTask(task, used) {
    const members = (state.team || []).filter(
      (member) => member.description === `team: ${task.owner}`
    );
    members.sort((a, b) => (b.started || 0) - (a.started || 0));
    const pick =
      members.find(
        (member) => member.status === "running" && !(used && used.has(member.id))
      ) ||
      members.find((member) => !(used && used.has(member.id))) ||
      members[0] ||
      null;
    if (pick && used) used.add(pick.id);
    return pick;
  }

  function truthy(value) {
    return value === true || value === 1 || value === "1";
  }

  function stageEventFor(taskId) {
    for (let i = teamActivity.length - 1; i >= 0; i -= 1) {
      if (teamActivity[i].task_id === taskId) return teamActivity[i];
    }
    return null;
  }

  function stageEventPayload(event) {
    if (!event) return {};
    try {
      return JSON.parse(event.payload || "{}");
    } catch {
      return {};
    }
  }

  function stageEventSummary(event) {
    const p = stageEventPayload(event);
    if (event.kind === "task_started") {
      return `started ${p.owner || "agent"}${p.title ? ` · ${p.title}` : ""}`;
    }
    if (event.kind === "task_finished") {
      return `${p.status || "finished"}${p.failure ? ` · ${p.failure}` : ""}${
        p.report ? ` · ${wbShort(p.report, 100)}` : ""
      }`;
    }
    if (event.kind === "gate") {
      return `${p.passed ? "PASS" : "FAIL"} · ${p.source || "gate"}${
        p.command ? ` · ${p.command}` : ""
      }${p.output ? ` · ${wbShort(p.output.split("\n")[0], 90)}` : ""}`;
    }
    if (event.kind === "verdict") {
      return `${String(p.verdict || "").toUpperCase()} · ${p.reviewer || "reviewer"}${
        p.findings ? ` · ${wbShort(p.findings, 100)}` : ""
      }`;
    }
    if (event.kind === "artifact") {
      const name = String(p.path || "").split(/[\\/]/).pop() || "artifact";
      return `${p.kind || "artifact"} · ${name}`;
    }
    if (event.kind === "cost") {
      return `${p.role || "agent"} · in ${p.input_tokens || 0} / out ${
        p.output_tokens || 0
      } tok`;
    }
    if (event.kind === "agent_round") {
      return `round ${p.round || "?"} · ${p.prompt_tokens || 0}+${
        p.completion_tokens || 0
      } tok · ${p.tool_calls || 0} tool(s) · ${p.elapsed_secs || 0}s`;
    }
    if (event.kind === "tool_call") {
      return `${p.tool || "tool"} ${p.target || ""}${p.ok ? "" : " · FAILED"} · ${
        p.ms || 0
      }ms`;
    }
    if (event.kind === "file_write") {
      return `${p.path || "file"} · ${p.bytes || 0} B${p.test ? " · test" : ""}`;
    }
    if (event.kind === "run_finished") {
      return `run finished: ${p.status || "?"}${p.last_error ? ` · ${wbShort(p.last_error, 90)}` : ""}`;
    }
    return `${event.actor || "harness"}${event.model ? ` · ${event.model}` : ""}`;
  }

  function stageTaskStatus(run, task) {
    if (task.status !== "running") return task.status || "pending";
    if (run.status === "paused") return "paused";
    if (["stopped", "blocked", "failed", "done"].includes(run.status)) {
      return "interrupted";
    }
    return "running";
  }

  function isTestFile(path) {
    return /(^|[\\/])tests?[\\/]|(^|[\\/])test_[^\\/]*\.|_test\.(py|rs|go)$|\.(test|spec)\.(js|ts|jsx|tsx)$/i.test(
      path || ""
    );
  }

  function stageBit(label, value) {
    const bit = document.createElement("span");
    const b = document.createElement("b");
    b.textContent = label;
    bit.append(b, document.createTextNode(` ${value}`));
    return bit;
  }

  function stageHeatEntries() {
    const files = new Map();
    const touch = (path, kind, bytes) => {
      if (!path) return;
      const key = path.replace(/\\/g, "/");
      const entry =
        files.get(key) || { path: key, writes: 0, reads: 0, bytes: 0, owned: false };
      if (kind === "write") {
        entry.writes += 1;
        entry.bytes += bytes || 0;
      } else if (kind === "read") {
        entry.reads += 1;
      } else if (kind === "owned") {
        entry.owned = true;
      }
      files.set(key, entry);
    };
    for (const task of (state.teamRun && state.teamRun.tasks) || []) {
      for (const file of task.files || []) touch(file, "owned", 0);
    }
    for (const event of teamActivity) {
      if (event.kind === "file_write") {
        const p = stageEventPayload(event);
        touch(p.path, "write", p.bytes);
      } else if (event.kind === "tool_call") {
        const p = stageEventPayload(event);
        if (["read", "read_file", "repo_map", "docs_read"].includes(p.tool) && p.target) {
          touch(p.target, "read", 0);
        }
      }
    }
    return Array.from(files.values()).sort(
      (a, b) =>
        b.writes - a.writes ||
        b.bytes - a.bytes ||
        Number(b.owned) - Number(a.owned) ||
        a.path.localeCompare(b.path)
    );
  }

  function openTeamFileDiff(path) {
    if (!teamFileDiff) return;
    teamFileDiff.hidden = false;
    teamFileDiff.open = true;
    if (teamFileDiffTitle) teamFileDiffTitle.textContent = `Diff · ${path}`;
    if (teamFileDiffBody) teamFileDiffBody.textContent = "loading…";
    const id = state.teamRun ? state.teamRun.id : undefined;
    ipc("team_file_diff", id ? { id, path } : { path })
      .then((data) => {
        if (teamFileDiffBody) teamFileDiffBody.textContent = data.diff || "(no diff)";
      })
      .catch((e) => {
        if (teamFileDiffBody) teamFileDiffBody.textContent = String(e);
      });
  }

  function renderStageHeatmap() {
    if (!teamHeatmap) return;
    teamHeatmap.replaceChildren();
    const entries = stageHeatEntries();
    if (teamHeatCount) teamHeatCount.textContent = `${entries.length} file(s)`;
    if (!entries.length) {
      const empty = document.createElement("span");
      empty.className = "team-heat-file";
      empty.textContent = "no file activity yet";
      teamHeatmap.append(empty);
      return;
    }
    for (const entry of entries) {
      const test = isTestFile(entry.path);
      const kind = test
        ? "test"
        : entry.writes
          ? "write"
          : entry.reads
            ? "read"
            : "owned";
      const chip = document.createElement("button");
      chip.className = "team-heat-file";
      chip.dataset.kind = kind;
      chip.textContent = `${entry.path}${entry.bytes ? ` · ${entry.bytes} B` : ""}`;
      chip.title = `${entry.path}\nreads ${entry.reads} · writes ${entry.writes} · ${entry.bytes} B${
        test ? "\ntest file" : ""
      }`;
      chip.addEventListener("click", () => openTeamFileDiff(entry.path));
      teamHeatmap.append(chip);
    }
  }

  function renderStageScreenshots() {
    if (!teamScreenshotWall) return;
    const shots = (teamScreenshots || []).filter((shot) => shot.exists);
    if (teamShotSection) teamShotSection.hidden = !shots.length;
    if (!shots.length) {
      teamScreenshotWall.replaceChildren();
      return;
    }
    if (teamShotCount) teamShotCount.textContent = `${shots.length} capture(s)`;
    const signature = shots.map((shot) => shot.path).join("|");
    if (signature !== teamScreenshotSignature) {
      teamScreenshotSignature = signature;
    }
    teamScreenshotWall.replaceChildren();
    for (const shot of shots) {
      const cached = teamScreenshotCache.get(shot.path);
      const button = document.createElement("button");
      button.title = shot.path;
      button.addEventListener("click", () =>
        ipc("team_open", { path: shot.path }).catch(showError)
      );
      if (cached) {
        const img = document.createElement("img");
        img.src = cached;
        img.alt = String(shot.path || "").split(/[\\/]/).pop() || "screenshot";
        button.append(img);
      } else {
        const empty = document.createElement("span");
        empty.className = "shot-empty";
        empty.textContent = "loading…";
        button.append(empty);
        if (!teamShotPending.has(shot.path)) {
          teamShotPending.add(shot.path);
          ipc("team_screenshot", { path: shot.path })
            .then((data) => {
              teamScreenshotCache.set(
                shot.path,
                `data:${data.mime || "image/png"};base64,${data.data || ""}`
              );
              teamShotPending.delete(shot.path);
              renderTeamStage();
            })
            .catch(() => {
              teamShotPending.delete(shot.path);
            });
        }
      }
      teamScreenshotWall.append(button);
    }
  }

  function renderStageGateConsole() {
    if (!teamGateConsole || !teamGateConsoleBody) return;
    const gateEvent = [...teamActivity]
      .reverse()
      .find((event) => event.kind === "gate");
    const payload = gateEvent ? stageEventPayload(gateEvent) : null;
    const run = state.teamRun || {};
    const text = payload
      ? `${payload.passed ? "PASS" : "FAIL"} · ${payload.source || "gate"} · ${
          payload.command || "(no command)"
        }\n\n${payload.output || ""}`
      : run.gate || "";
    teamGateConsole.hidden = !text;
    if (!text) return;
    teamGateConsoleBody.textContent = text;
    const summary = teamGateConsole.querySelector("summary");
    if (summary) {
      summary.textContent = payload
        ? `Gate · ${payload.passed ? "PASS" : "FAIL"} · ${payload.source || "gate"}`
        : "Gate";
    }
  }

  function stageTimelineSource() {
    if (!teamTimeline.length) return teamActivity;
    const known = new Set(teamTimeline.map((event) => event.id));
    let added = false;
    for (const event of teamActivity) {
      if (!known.has(event.id)) {
        teamTimeline.push(event);
        known.add(event.id);
        added = true;
      }
    }
    if (added) teamTimeline.sort((a, b) => (a.id || 0) - (b.id || 0));
    return teamTimeline;
  }

  function renderReplay() {
    if (!teamReplay) return;
    const source = stageTimelineSource();
    const show = teamStageTraceOpen && source.length > 0;
    teamReplay.hidden = !show;
    if (!show) {
      if (teamReplayTimer) {
        clearInterval(teamReplayTimer);
        teamReplayTimer = 0;
      }
      return;
    }
    if (teamReplayRange) {
      teamReplayRange.max = String(Math.max(0, source.length - 1));
      const index = teamReplayIndex >= 0 ? Math.min(teamReplayIndex, source.length - 1) : 0;
      teamReplayRange.value = String(index);
    }
    if (teamReplayTime) {
      const event = source[teamReplayIndex >= 0 ? teamReplayIndex : 0];
      teamReplayTime.textContent = event?.ts
        ? new Date(event.ts * 1000).toLocaleTimeString()
        : `${source.length} event(s)`;
    }
    if (teamReplayDetail) {
      const event = source[teamReplayIndex];
      if (event) {
        let body = "";
        try {
          body = JSON.stringify(JSON.parse(event.payload || "{}"), null, 2);
        } catch {
          body = event.payload || "";
        }
        teamReplayDetail.textContent = `${event.kind || "event"}${
          event.task_id ? ` · ${event.task_id}` : ""
        } · ${new Date((event.ts || 0) * 1000).toLocaleTimeString()}\n${body}`;
      } else {
        teamReplayDetail.textContent = "press play or drag the scrubber";
      }
    }
    document.querySelectorAll(".team-stage-event[data-event-index]").forEach((row) => {
      row.classList.toggle(
        "is-current",
        Number(row.dataset.eventIndex) === teamReplayIndex
      );
    });
    if (teamReplayPlay) teamReplayPlay.textContent = teamReplayTimer ? "pause" : "play";
  }

  function loadTeamTimeline() {
    const id = state.teamRun ? state.teamRun.id : undefined;
    if (!id) return;
    if (teamTimeline.length && teamTimelineRun === id) {
      renderReplay();
      return;
    }
    ipc("team_timeline", { id })
      .then((data) => {
        if (state.teamRun && state.teamRun.id !== data.run) return;
        teamTimeline = data.events || [];
        teamTimelineRun = data.run || id;
        renderTeamStage();
      })
      .catch(() => {});
  }

  function setReplayIndex(index) {
    const source = stageTimelineSource();
    if (!source.length) return;
    teamReplayIndex = Math.max(0, Math.min(source.length - 1, index));
    renderReplay();
  }

  function toggleReplay() {
    if (teamReplayTimer) {
      clearInterval(teamReplayTimer);
      teamReplayTimer = 0;
      renderReplay();
      return;
    }
    if (!teamTimeline.length) loadTeamTimeline();
    const source = stageTimelineSource();
    if (teamReplayIndex < 0 || teamReplayIndex >= source.length - 1) {
      teamReplayIndex = 0;
    }
    teamReplayTimer = setInterval(() => {
      const now = stageTimelineSource();
      if (!now.length || teamReplayIndex >= now.length - 1) {
        clearInterval(teamReplayTimer);
        teamReplayTimer = 0;
        renderReplay();
        return;
      }
      teamReplayIndex += 1;
      renderReplay();
    }, 800);
    renderReplay();
  }

  function renderTeamStage() {
    if (!teamStage) return;
    const run = state.teamRun;
    const tasks = (run && run.tasks) || [];
    const show = !!run && tasks.length > 0 && !teamStageHidden;
    teamStage.hidden = !show;
    if (teamCenter) teamCenter.classList.toggle("has-stage", show);
    if (!show) {
      if (teamDrawerTask) closeTeamTaskDrawer();
      return;
    }
    if (teamCenterEmblem && !teamCenterEmblem.textContent) {
      teamCenterEmblem.textContent = TEAM_EMBLEM;
    }
    const now = Math.floor(Date.now() / 1000);
    const done = tasks.filter(
      (task) => task.status === "done" || task.status === "skipped"
    ).length;
    const running = tasks.filter(
      (task) => stageTaskStatus(run, task) === "running"
    ).length;
    const blocked = tasks.filter((task) => {
      const status = stageTaskStatus(run, task);
      return status === "blocked" || status === "failed";
    }).length;
    const interrupted = tasks.filter(
      (task) => stageTaskStatus(run, task) === "interrupted"
    ).length;
    const members = state.team || [];
    const tokens = members.reduce(
      (sum, member) =>
        sum + (member.prompt_tokens || 0) + (member.completion_tokens || 0),
      0
    );
    if (teamStageSummary) {
      teamStageSummary.textContent = `${run.status || "unknown"} · ${done}/${tasks.length} done · ${running} running${
        blocked ? ` · ${blocked} blocked` : ""
      }${interrupted ? ` · ${interrupted} interrupted` : ""} · ${tokens} tok · ${shortDuration(
        now - (run.created || now)
      )}`;
    }
    if (teamStageStrip) {
      teamStageStrip.replaceChildren();
      teamStageStrip.append(
        stageBit("slots", run.max_parallel || 1),
        stageBit("elapsed", shortDuration(now - (run.created || now)))
      );
      if (run.isolate_writers) teamStageStrip.append(stageBit("writers", "worktrees"));
      if (run.plan_with_edge0) teamStageStrip.append(stageBit("planner", "Edge0"));
      if (run.long_run) teamStageStrip.append(stageBit("budget", "long run"));
      const gate = run.gate_pending
        ? "pending"
        : run.gate
          ? (run.gate.split("\n")[0] || "").trim()
          : "none";
      teamStageStrip.append(stageBit("gate", gate));
      if (run.last_error && run.status === "blocked") {
        teamStageStrip.append(stageBit("blocked", wbShort(run.last_error, 120)));
      }
    }
    if (teamStageCards) {
      teamStageCards.replaceChildren();
      const rank = (status) =>
        status === "running"
          ? 0
          : status === "pending" || status === "ready"
            ? 1
            : status === "blocked" ||
                status === "failed" ||
                status === "paused" ||
                status === "interrupted"
              ? 2
              : 3;
      const ordered = tasks.slice().sort((a, b) => {
        const byRank = rank(stageTaskStatus(run, a)) - rank(stageTaskStatus(run, b));
        if (byRank !== 0) return byRank;
        return (b.started || 0) - (a.started || 0);
      });
      const usedMembers = new Set();
      for (const task of ordered) {
        const status = stageTaskStatus(run, task);
        const member = teamMemberForTask(task, usedMembers);
        const event = stageEventFor(task.id);
        const active = status === "running";
        const started = task.started || (active ? now : 0);
        const finished = task.finished || (active ? now : started);
        const elapsed = Math.max(0, finished - started);
        const budgetSecs = task.budget_secs || 0;
        const memberTokens =
          (member ? (member.prompt_tokens || 0) + (member.completion_tokens || 0) : 0);
        const budgetTokens = task.budget_tokens || 0;
        const timePct = budgetSecs ? Math.min(100, (elapsed / budgetSecs) * 100) : 0;
        const tokenPct = budgetTokens
          ? Math.min(100, (memberTokens / budgetTokens) * 100)
          : 0;
        const card = document.createElement("div");
        card.className = "team-stage-card";
        card.dataset.status = status;
        card.title = `${task.id} · ${task.title}${task.failure ? ` · ${task.failure}` : ""}`;

        const top = document.createElement("div");
        top.className = "team-stage-top";
        const chip = document.createElement("span");
        chip.className = "team-stage-chip";
        chip.textContent = status;
        const title = document.createElement("span");
        title.className = "team-stage-title";
        title.textContent = `${task.phase || "task"} · ${task.title || task.id}`;
        top.append(chip, title);

        const who = document.createElement("div");
        who.className = "team-stage-who";
        who.textContent = `${task.owner || "agent"} · ${member?.agent || task.agent || "agent"}${
          member?.model ? ` · ${member.model}` : ""
        }${task.attempts ? ` · try ${task.attempts}` : ""}`;

        const action = document.createElement("div");
        action.className = "team-stage-action";
        if (active) {
          const rounds = member?.rounds || 0;
          const payload = event ? stageEventPayload(event) : {};
          if (event?.kind === "tool_call") {
            action.textContent = `${payload.tool || "tool"} ${wbShort(
              payload.target || "",
              60
            )} · ${shortDuration(elapsed)}`;
          } else if (event?.kind === "file_write") {
            action.textContent = `wrote ${wbShort(payload.path || "", 60)} · ${shortDuration(
              elapsed
            )}`;
          } else if (event?.kind === "agent_round") {
            action.textContent = `round ${payload.round || rounds || "?"} · ${
              memberTokens || (payload.prompt_tokens || 0) + (payload.completion_tokens || 0)
            } tok · ${shortDuration(elapsed)}`;
          } else {
            action.textContent = `${rounds ? `round ${rounds}` : "model turn"} · ${shortDuration(
              elapsed
            )}${memberTokens ? ` · ${memberTokens} tok` : ""}`;
          }
          action.dataset.state = "active";
        } else if (status === "paused") {
          action.textContent = "paused while this task was running";
        } else if (status === "interrupted") {
          action.textContent = "interrupted by run stop";
        } else if (status === "pending" || status === "ready") {
          const deps = (task.depends_on || []).filter(Boolean);
          action.textContent = deps.length ? `waiting on ${deps.join(", ")}` : "queued";
        } else if (status === "blocked" || status === "failed") {
          action.textContent = `failure: ${task.failure || status}`;
          action.dataset.state = "error";
        } else {
          action.textContent = `finished in ${shortDuration(elapsed)}`;
        }

        const last = document.createElement("div");
        last.className = "team-stage-last";
        const reportLine = String((member && member.report) || task.report || "")
          .trim()
          .split("\n")[0];
        last.textContent = reportLine
          ? wbShort(reportLine, 130)
          : event
            ? wbShort(stageEventSummary(event), 130)
            : task.files?.length
              ? `owns ${task.files.join(", ")}`
              : "no activity yet";

        const bar = document.createElement("div");
        bar.className = "team-stage-bar";
        const fill = document.createElement("span");
        fill.style.width = `${Math.max(timePct, tokenPct)}%`;
        bar.append(fill);

        const files = document.createElement("div");
        files.className = "team-stage-files";
        for (const file of (task.files || []).slice(0, 4)) {
          const tag = document.createElement("span");
          tag.className = "team-stage-file";
          tag.dataset.test = isTestFile(file) ? "1" : "0";
          tag.textContent = file;
          tag.title = file;
          files.append(tag);
        }

        card.append(top, who, action, last, bar, files);
        const notes = (run.task_steering || []).filter((note) => note.task === task.id);
        if (notes.length) {
          const count = document.createElement("div");
          count.className = "team-stage-steer-count";
          count.textContent = `${notes.length} targeted steer note(s) pending`;
          card.append(count);
        }
        if (!["done", "skipped"].includes(status)) {
          const steer = document.createElement("div");
          steer.className = "team-stage-steer";
          const input = document.createElement("input");
          input.type = "text";
          input.placeholder = "steer this agent…";
          input.setAttribute("aria-label", `Steer ${task.owner}`);
          const send = document.createElement("button");
          send.className = "ghost";
          send.textContent = "steer";
          const submit = () => {
            const text = input.value.trim();
            if (!text) return;
            send.disabled = true;
            ipc("team_steer", { task: task.id, text })
              .then(() => {
                input.value = "";
                setStatus("targeted steer queued", `${task.id} · ${task.title}`);
                refreshTeam();
              })
              .catch(showError)
              .finally(() => {
                send.disabled = false;
              });
          };
          send.addEventListener("click", (event) => {
            event.stopPropagation();
            submit();
          });
          input.addEventListener("click", (event) => event.stopPropagation());
          input.addEventListener("keydown", (event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              event.stopPropagation();
              submit();
            }
          });
          steer.append(input, send);
          card.append(steer);
        }
        card.addEventListener("click", () => {
          openTeamTaskDrawer(task.id);
          if (member) {
            selectTeamMember(member.id);
          } else {
            setStatus("task focus", `${task.id} · ${task.title}`);
          }
        });
        teamStageCards.append(card);
      }
    }
    if (teamStageEvents) {
      teamStageEvents.hidden = !teamStageTraceOpen;
      if (teamStageTraceOpen) {
        teamStageEvents.replaceChildren();
        const source = stageTimelineSource();
        const start = Math.max(0, source.length - 300);
        const recent = source.slice(start);
        if (!recent.length) {
          const empty = document.createElement("div");
          empty.className = "team-stage-event";
          empty.textContent = "no typed activity yet; task events start with the next save";
          teamStageEvents.append(empty);
        }
        recent.forEach((event, index) => {
          const row = document.createElement("div");
          row.className = "team-stage-event";
          row.dataset.eventIndex = String(start + index);
          const when = document.createElement("span");
          when.textContent = event.ts
            ? new Date(event.ts * 1000).toLocaleTimeString()
            : "";
          const kind = document.createElement("span");
          kind.className = "ev-kind";
          kind.textContent = event.kind || "event";
          const body = document.createElement("span");
          body.className = "ev-body";
          body.textContent = stageEventSummary(event);
          body.title = event.payload || "";
          row.append(when, kind, body);
          row.addEventListener("click", () => setReplayIndex(start + index));
          teamStageEvents.append(row);
        });
      }
    }
    renderStageHeatmap();
    renderStageScreenshots();
    renderStageGateConsole();
    if (teamStageTrace) {
      teamStageTrace.textContent = teamStageTraceOpen ? "hide trace" : "trace";
    }
    renderReplay();
  }

  const teamPage = document.querySelector('.page[data-page="team"]');

  function teamPageVisible() {
    return !!(teamPage && !teamPage.hidden);
  }

  function renderTeamChrome() {
    const active = !!state.teamChat;
    const run = state.teamRun;
    const runActive = !!(run && (run.status === "running" || run.status === "planning"));
    const working = state.generating || runActive;
    if (teamStart) teamStart.hidden = active;
    if (teamChatEl) teamChatEl.hidden = false;
    if (teamComposer) teamComposer.hidden = !active;
    if (teamDraft) teamDraft.disabled = !active;
    if (teamSend) {
      teamSend.disabled = !active || (!working && !(teamDraft && teamDraft.value.trim()));
    }
    if (teamStop) teamStop.disabled = !active || !working;
    if (teamStatus) {
      teamStatus.textContent = !active
        ? "no active team"
        : working
          ? "running"
          : run
            ? run.status
            : "ready";
    }
    const hint = $("#team-hint");
    if (hint) {
      hint.textContent = working
        ? "Enter steers the running team | Shift+Enter newline"
        : "Enter sends | Shift+Enter newline";
    }
  }

  function renderTeamChat() {
    if (!teamChatEl) return;
    const entries = state.teamChat ? state.entries || [] : [];
    const near = teamChatEl.scrollHeight - teamChatEl.scrollTop - teamChatEl.clientHeight < 80;
    teamChatEl.replaceChildren();
    if (!entries.length) {
      const empty = document.createElement("div");
      empty.className = "team-empty";
      const art = document.createElement("pre");
      art.className = "team-emblem";
      art.setAttribute("aria-hidden", "true");
      art.textContent = TEAM_EMBLEM;
      const wrap = document.createElement("div");
      wrap.className = "team-emblem-wrap";
      wrap.append(art);
      const hint = document.createElement("div");
      hint.className = "meta team-chat-empty";
      hint.textContent = state.teamChat
        ? "send a message to steer the team."
        : "start a team above, or open a team chat from the sidebar.";
      empty.append(wrap, hint);
      teamChatEl.append(empty);
      return;
    }
    entries.forEach((entry, i) => teamChatEl.append(bubbleEl(entry, i)));
    if (near) teamChatEl.scrollTop = teamChatEl.scrollHeight;
  }

  function renderTeamRun() {
    renderTeamStage();
    const run = state.teamRun;
    if (teamRun) teamRun.hidden = !run;
    if (teamTasks) teamTasks.hidden = !run || !(run.tasks || []).length;
    if (teamTaskList) teamTaskList.replaceChildren();
    if (!run) {
      if (teamWorkbenchOpen) closeTeamWorkbench();
      if (teamSummary) teamSummary.hidden = true;
      if (teamRunStatus) teamRunStatus.textContent = "no run";
      if (teamTaskCount) teamTaskCount.textContent = "";
      return;
    }
    const finished = ["done", "blocked", "failed", "stopped"].includes(run.status);
    const finalSummary = run.final_summary || "";
    if (teamSummary) teamSummary.hidden = !finished || !finalSummary;
    if (teamSummaryStatus) teamSummaryStatus.textContent = finished ? run.status : "";
    if (teamSummaryBody) teamSummaryBody.textContent = finalSummary;
    const conflict = run.conflict;
    if (teamConflict) teamConflict.hidden = !conflict;
    if (conflict) {
      if (teamConflictStatus) teamConflictStatus.textContent = conflict.task || "";
      if (teamConflictBody) {
        teamConflictBody.textContent = [
          `task: ${conflict.title || conflict.task} (${conflict.task})`,
          `worktree: ${conflict.path}`,
          `base commit: ${conflict.head || "(unknown)"}`,
          `files: ${(conflict.files || []).join(", ") || "(none)"}`,
          conflict.markers ? "markers: written; edit the files, then commit resolved" : "",
          "",
          conflict.error || "",
        ]
          .filter((line, index, lines) => line || lines[index - 1] !== "")
          .join("\n");
      }
      if (teamConflictFiles) {
        teamConflictFiles.replaceChildren();
        for (const entry of conflict.diff || []) {
          const details = document.createElement("details");
          const summary = document.createElement("summary");
          summary.textContent = entry.file;
          const pre = document.createElement("pre");
          pre.textContent = entry.diff || "";
          details.append(summary, pre);
          teamConflictFiles.append(details);
        }
      }
    } else if (teamConflictFiles) {
      teamConflictFiles.replaceChildren();
    }
    if (teamRunStatus) teamRunStatus.textContent = run.status || "unknown";
    if (teamRunProgress) {
      teamRunProgress.textContent = `${run.summary || ""}${
        run.isolate_writers ? " · isolated worktrees" : ""
      }${run.plan_with_edge0 ? " · Edge0 plan" : ""}${run.long_run ? " · long run" : ""}${
        run.max_parallel ? ` · ${run.max_parallel} slot(s)` : ""
      }${run.running ? ` · ${run.running} running` : ""}`;
    }
    const tasks = run.tasks || [];
    const runActive = ["running", "planning", "paused"].includes(run.status);
    const current = runActive
      ? tasks.find((task) => task.status === "running") ||
        tasks.find((task) => task.status === "pending")
      : null;
    if (teamRunTask) {
      teamRunTask.textContent = current
        ? `current: ${current.phase} · ${current.owner} · ${current.title}`
        : run.status === "done"
          ? "all tasks done"
          : run.last_error || "";
    }
    if (teamRunGate) {
      const bits = [];
      if (run.isolate_writers) bits.push("isolated worktrees");
      if (run.gate_pending) bits.push("gate pending");
      else if (run.gate) bits.push((run.gate.split("\n")[0] || "").trim());
      if (run.review) {
        const verdict = (run.review.split("\n") || []).find((line) =>
          line.trim().toUpperCase().startsWith("VERDICT:")
        );
        bits.push(verdict || (run.review.split("\n")[0] || "").trim());
      }
      if (run.last_error && run.status === "blocked") bits.push(run.last_error);
      teamRunGate.textContent = bits.filter(Boolean).join(" · ");
    }
    if (teamStageToggle) {
      teamStageToggle.disabled = !run || !tasks.length;
      teamStageToggle.textContent = teamStageHidden ? "stage" : "chat";
    }
    if (teamPause) teamPause.disabled = !run.can_pause;
    if (teamResume) teamResume.disabled = !run.can_resume;
    if (teamTaskCount) {
      const done = tasks.filter((task) => task.status === "done").length;
      teamTaskCount.textContent = `${done}/${tasks.length}`;
    }
    if (!teamTaskList) return;
    for (const task of tasks) {
      const row = document.createElement("div");
      row.className = "team-task-row";
      row.dataset.status = task.status || "pending";
      row.title = (task.files || []).length
        ? `files: ${task.files.join(", ")}`
        : task.report || task.title || "";
      const status = document.createElement("span");
      status.className = "task-status";
      status.textContent = task.status || "pending";
      const title = document.createElement("span");
      title.className = "task-title";
      title.textContent = `${task.phase} · ${task.title}`;
      const owner = document.createElement("span");
      owner.className = "task-owner";
      const secs = task.budget_secs || 0;
      const tokens = task.budget_tokens || 0;
      const window =
        secs || tokens
          ? ` · ${secs >= 3600 ? `${(secs / 3600).toFixed(1)}h` : `${Math.round(secs / 60)}m`}/${Math.round(
              tokens / 1000
            )}k tok`
          : "";
      owner.textContent = `${task.owner}${task.attempts ? ` · try ${task.attempts}` : ""}${
        task.failure ? ` · ${task.failure}` : ""
      }${window}`;
      row.append(status, title, owner);
      row.addEventListener("click", () => {
        const member = (state.team || []).find(
          (item) => item.description === `team: ${task.owner}`
        );
        if (member) selectTeamMember(member.id);
      });
      teamTaskList.append(row);
    }
    window.__ps.codeTeamChanged?.();
  }

  function wbWhen(ts) {
    if (!ts) return "";
    try {
      return new Date(ts * 1000).toLocaleTimeString();
    } catch {
      return "";
    }
  }

  function wbShort(text, limit = 160) {
    const clean = String(text || "").replace(/\s+/g, " ").trim();
    return clean.length > limit ? `${clean.slice(0, limit)}…` : clean;
  }

  function wbButton(className, text, onClick) {
    const row = document.createElement("button");
    row.className = className;
    row.textContent = text;
    if (onClick) row.addEventListener("click", onClick);
    return row;
  }

  function renderTeamWorkbench() {
    if (!teamWorkbench) return;
    teamWorkbench.hidden = !teamWorkbenchOpen;
    if (!teamWorkbenchOpen) return;
    const data = teamWorkbenchData;
    if (!data) {
      if (teamWbMetrics) teamWbMetrics.textContent = "loading…";
      return;
    }
    const events = data.events || [];
    const artifacts = data.artifacts || [];
    const verdicts = data.verdicts || [];
    const costs = data.costs || [];
    const evals = data.evals || [];
    const tokens = costs.reduce(
      (sum, cost) => sum + (cost.input_tokens || 0) + (cost.output_tokens || 0),
      0
    );
    if (teamWbMetrics) {
      teamWbMetrics.textContent = `${events.length} events · ${artifacts.length} artifact(s) · ${verdicts.length} verdict(s) · ${tokens} tok · ${evals.length} eval(s)`;
    }
    if (teamWbEvents) {
      teamWbEvents.replaceChildren();
      if (!events.length) {
        teamWbEvents.append(wbButton("team-wb-row", "no events yet; the next save starts the log"));
      }
      events.forEach((event, index) => {
        const row = document.createElement("div");
        row.className = "team-wb-row";
        row.dataset.index = String(index);
        const head = document.createElement("div");
        const kind = document.createElement("span");
        kind.className = "wb-kind";
        kind.textContent = event.kind || "event";
        head.append(kind);
        const bits = [
          event.task_id ? ` · ${event.task_id}` : "",
          event.actor ? ` · ${event.actor}` : "",
          event.model ? ` · ${event.model}` : "",
          event.ts ? ` · ${wbWhen(event.ts)}` : "",
        ];
        head.append(document.createTextNode(bits.join("")));
        const payload = document.createElement("div");
        payload.className = "wb-meta";
        payload.textContent = wbShort(event.payload, 220);
        row.append(head, payload);
        row.addEventListener("click", () => {
          const pre = row.querySelector("pre");
          if (pre) {
            pre.remove();
            return;
          }
          const detail = document.createElement("pre");
          try {
            detail.textContent = JSON.stringify(JSON.parse(event.payload), null, 2);
          } catch {
            detail.textContent = event.payload || "";
          }
          row.append(detail);
        });
        teamWbEvents.append(row);
      });
    }
    if (teamWbArtifacts) {
      teamWbArtifacts.replaceChildren();
      if (!artifacts.length) {
        teamWbArtifacts.append(wbButton("team-wb-row", "no artifacts yet"));
      }
      for (const artifact of artifacts) {
        const name = String(artifact.path || "").split(/[\\/]/).pop() || artifact.path;
        const row = wbButton(
          "team-wb-row",
          `${artifact.kind} · ${name} · ${Math.round((artifact.bytes || 0) / 1024)} KiB · ${String(
            artifact.sha256 || ""
          ).slice(0, 12)}`,
          () => ipc("team_open", { path: artifact.path }).catch(showError)
        );
        row.title = artifact.path || "";
        teamWbArtifacts.append(row);
      }
    }
    if (teamWbVerdicts) {
      teamWbVerdicts.replaceChildren();
      if (!verdicts.length) {
        teamWbVerdicts.append(wbButton("team-wb-row", "no verdict yet"));
      }
      for (const verdict of verdicts) {
        const row = document.createElement("div");
        row.className = "team-wb-row";
        const head = document.createElement("div");
        head.textContent = `${String(verdict.verdict || "").toUpperCase()} · ${
          verdict.reviewer || "reviewer"
        }${verdict.model ? ` · ${verdict.model}` : ""}${verdict.ts ? ` · ${wbWhen(verdict.ts)}` : ""}`;
        const body = document.createElement("div");
        body.className = "wb-meta";
        body.textContent = wbShort(verdict.findings, 240);
        row.append(head, body);
        teamWbVerdicts.append(row);
      }
    }
    if (teamWbCosts) {
      teamWbCosts.replaceChildren();
      if (!costs.length) {
        teamWbCosts.append(wbButton("team-wb-row", "no cost rows yet"));
      }
      for (const cost of costs) {
        const row = document.createElement("div");
        row.className = "team-wb-row";
        row.textContent = `${cost.task_id || "run"} · ${cost.role || "member"} · ${
          cost.model || "model"
        } · in ${cost.input_tokens || 0} / out ${cost.output_tokens || 0} · $${
          Number(cost.usd || 0).toFixed(4)
        }`;
        teamWbCosts.append(row);
      }
    }
    if (teamWbGates) {
      teamWbGates.replaceChildren();
      const gates = events.filter((event) => event.kind === "gate");
      if (!gates.length) {
        teamWbGates.append(wbButton("team-wb-row", "no gate has run yet"));
      }
      for (const gate of gates) {
        let payload = {};
        try {
          payload = JSON.parse(gate.payload || "{}");
        } catch {}
        const row = document.createElement("div");
        row.className = "team-wb-row";
        const head = document.createElement("div");
        head.textContent = `${payload.passed ? "PASS" : "FAIL"} · ${
          payload.source || "gate"
        } · ${payload.command || "(no command)"}`;
        const body = document.createElement("div");
        body.className = "wb-meta";
        body.textContent = wbShort(payload.output || gate.payload, 220);
        row.append(head, body);
        teamWbGates.append(row);
      }
    }
    if (teamWbDiff) {
      teamWbDiff.textContent = data.diff || "(no diff recorded)";
    }
    if (teamWbShots) {
      teamWbShots.replaceChildren();
      for (const shot of data.screenshots || []) {
        const name = String(shot.path || "").split(/[\\/]/).pop() || shot.path;
        teamWbShots.append(
          wbButton(`ghost${shot.exists ? "" : " danger"}`, name, () =>
            ipc("team_open", { path: shot.path }).catch(showError)
          )
        );
      }
    }
  }

  function loadTeamWorkbench() {
    const id = state.teamRun ? state.teamRun.id : undefined;
    return ipc("team_workbench", id ? { id } : {})
      .then((data) => {
        teamWorkbenchData = data;
        renderTeamWorkbench();
      })
      .catch((e) => {
        if (teamWbMetrics) teamWbMetrics.textContent = String(e);
      });
  }

  function openTeamWorkbench() {
    teamWorkbenchOpen = true;
    renderTeamWorkbench();
    loadTeamWorkbench();
  }

  function closeTeamWorkbench() {
    teamWorkbenchOpen = false;
    teamWorkbenchData = null;
    if (teamWbReplayTimer) {
      clearInterval(teamWbReplayTimer);
      teamWbReplayTimer = 0;
    }
    teamWbCursor = -1;
    renderTeamWorkbench();
  }

  function replayTeamWorkbench() {
    if (!teamWorkbenchOpen) openTeamWorkbench();
    if (!teamWbEvents) return;
    if (teamWbReplayTimer) {
      clearInterval(teamWbReplayTimer);
      teamWbReplayTimer = 0;
    }
    const rows = Array.from(teamWbEvents.children);
    if (!rows.length) return;
    teamWbCursor = -1;
    teamWbReplayTimer = setInterval(() => {
      rows.forEach((row) => row.classList.remove("is-current"));
      teamWbCursor += 1;
      if (teamWbCursor >= rows.length) {
        clearInterval(teamWbReplayTimer);
        teamWbReplayTimer = 0;
        teamWbCursor = -1;
        return;
      }
      const row = rows[teamWbCursor];
      row.classList.add("is-current");
      if (!row.querySelector("pre")) row.click();
      row.scrollIntoView({ block: "nearest" });
    }, 700);
  }

  function exportTeamWorkbench() {
    const id = state.teamRun ? state.teamRun.id : undefined;
    ipc("team_workbench_export", id ? { id } : {})
      .then((data) => {
        setStatus("workbench exported", data.path || "");
        if (data.path) ipc("team_open", { path: data.path }).catch(() => {});
      })
      .catch(showError);
  }

  function closeTeamTaskDrawer() {
    teamDrawerTask = "";
    if (teamDrawer) teamDrawer.hidden = true;
    for (const el of [teamDrawerPrompt, teamDrawerReport, teamDrawerTools, teamDrawerDiff, teamDrawerGate, teamDrawerEvidence, teamDrawerShots]) {
      if (el) el.replaceChildren();
    }
    if (teamDrawerTitle) teamDrawerTitle.textContent = "";
  }

  function drawerEventRow(event) {
    const p = stageEventPayload(event);
    const row = document.createElement("div");
    row.className = "team-drawer-tool";
    const head = document.createElement("div");
    head.className = "td-head";
    const kind = document.createElement("span");
    kind.className = "td-kind";
    const target = document.createElement("span");
    target.className = "td-target";
    const outcome = document.createElement("span");
    outcome.className = "td-ok";
    let detail = "";
    if (event.kind === "agent_round") {
      kind.textContent = "round";
      target.textContent = `round ${p.round || "?"}${p.model ? ` · ${p.model}` : ""}`;
      outcome.textContent = `${p.prompt_tokens || 0}+${p.completion_tokens || 0} tok · ${
        p.elapsed_secs || 0
      }s`;
      detail = JSON.stringify(p, null, 2);
    } else if (event.kind === "tool_call") {
      kind.textContent = "tool";
      target.textContent = `${p.tool || "tool"} ${p.target || ""}`.trim();
      outcome.textContent = `${p.ok ? "ok" : "fail"} · ${p.ms || 0}ms`;
      outcome.dataset.ok = p.ok ? "1" : "0";
      detail = p.result || "";
    } else if (event.kind === "file_write") {
      kind.textContent = "write";
      target.textContent = p.path || "file";
      outcome.textContent = `${p.bytes || 0} B${p.test ? " · test" : ""}`;
      detail = JSON.stringify(p, null, 2);
    } else {
      kind.textContent = event.kind || "event";
      target.textContent = stageEventSummary(event);
      detail = event.payload || "";
    }
    if (event.ts) {
      target.title = `${new Date(event.ts * 1000).toLocaleTimeString()} · ${target.textContent}`;
    }
    head.append(kind, target, outcome);
    row.append(head);
    if (detail) {
      row.addEventListener("click", () => {
        const open = row.querySelector("pre");
        if (open) {
          open.remove();
          return;
        }
        const pre = document.createElement("pre");
        pre.textContent = detail;
        row.append(pre);
      });
    }
    return row;
  }

  function renderTeamTaskDrawer(data) {
    if (!teamDrawer || !data) return;
    const task = data.task || {};
    if (teamDrawerTitle) {
      teamDrawerTitle.textContent = `${task.id || ""} · ${task.phase || "task"} · ${
        task.title || ""
      } · ${task.status || ""}`;
    }
    if (teamDrawerPrompt) {
      teamDrawerPrompt.textContent = data.prompt || task.prompt || "(no prompt recorded)";
    }
    if (teamDrawerReport) {
      teamDrawerReport.textContent = task.report || task.evidence?.join("\n") || "(no report yet)";
    }
    if (teamDrawerTools) {
      teamDrawerTools.replaceChildren();
      const events = (data.events || []).filter((event) =>
        ["agent_round", "tool_call", "file_write"].includes(event.kind)
      );
      if (!events.length) {
        const empty = document.createElement("div");
        empty.className = "team-drawer-tool";
        empty.textContent =
          "no tool events yet; new runs record rounds and tool calls, imported runs do not";
        teamDrawerTools.append(empty);
      }
      for (const event of events) teamDrawerTools.append(drawerEventRow(event));
    }
    if (teamDrawerDiff) {
      teamDrawerDiff.textContent = data.diff || "(no diff recorded)";
    }
    if (teamDrawerGate) {
      teamDrawerGate.textContent = data.gate || "(no gate configured)";
    }
    if (teamDrawerEvidence) {
      teamDrawerEvidence.replaceChildren();
      for (const entry of data.evidence || []) {
        const row = document.createElement("div");
        row.className = "team-drawer-tool";
        row.textContent = entry;
        teamDrawerEvidence.append(row);
      }
      for (const artifact of data.artifacts || []) {
        const name = String(artifact.path || "").split(/[\\/]/).pop() || artifact.path;
        teamDrawerEvidence.append(
          wbButton(
            "ghost",
            `${artifact.kind || "artifact"} · ${name} · ${Math.round(
              (artifact.bytes || 0) / 1024
            )} KiB`,
            () => ipc("team_open", { path: artifact.path }).catch(showError)
          )
        );
      }
      if (!teamDrawerEvidence.children.length) {
        const empty = document.createElement("div");
        empty.className = "team-drawer-tool";
        empty.textContent = "no evidence bundle yet";
        teamDrawerEvidence.append(empty);
      }
    }
    if (teamDrawerShots) {
      teamDrawerShots.replaceChildren();
      for (const shot of data.screenshots || []) {
        const name = String(shot.path || "").split(/[\\/]/).pop() || shot.path;
        teamDrawerShots.append(
          wbButton(`ghost${shot.exists ? "" : " danger"}`, name, () =>
            ipc("team_open", { path: shot.path }).catch(showError)
          )
        );
      }
      if (!teamDrawerShots.children.length) {
        const empty = document.createElement("div");
        empty.className = "team-drawer-tool";
        empty.textContent = "no screenshots";
        teamDrawerShots.append(empty);
      }
    }
  }

  function openTeamTaskDrawer(taskId) {
    if (!teamDrawer || !taskId) return;
    teamDrawerTask = taskId;
    teamDrawer.hidden = false;
    if (teamDrawerTitle) teamDrawerTitle.textContent = `${taskId} · loading…`;
    const id = state.teamRun ? state.teamRun.id : undefined;
    ipc("team_task_detail", id ? { id, task: taskId } : { task: taskId })
      .then((data) => {
        if (teamDrawerTask !== taskId) return;
        renderTeamTaskDrawer(data);
      })
      .catch((e) => {
        if (teamDrawerTitle) teamDrawerTitle.textContent = `${taskId} · ${String(e)}`;
      });
  }

  function refreshTeamRun() {
    return ipc("team_status")
      .then((data) => {
        state.teamRun = data.run || null;
        teamActivity = Array.isArray(data.activity) ? data.activity : [];
        teamScreenshots = Array.isArray(data.screenshots) ? data.screenshots : [];
        if (state.teamRun && teamTimelineRun !== state.teamRun.id) {
          teamTimeline = [];
          teamTimelineRun = state.teamRun.id;
          teamReplayIndex = -1;
        }
        if (data.team || data.run) state.teamChat = true;
        renderTeamRun();
        renderTeamChrome();
        return data;
      })
      .catch(() => null);
  }

  function startTeam() {
    if (state.generating) {
      setStatus("stop the current turn first", "");
      return;
    }
    const goal = teamGoal ? teamGoal.value.trim() : "";
    if (!goal) {
      teamGoal?.focus();
      return;
    }
    const preset = teamPreset ? teamPreset.value : "web";
    const isolate = !!$("#team-isolate")?.checked;
    const edgePlan = !!$("#team-edge")?.checked;
    const longRun = !!$("#team-long")?.checked;
    const debate = !!$("#team-debate")?.checked;
    if (teamGoal) teamGoal.value = "";
    ipc("team_start", { goal, preset, isolate, edge_plan: edgePlan, long_run: longRun, debate })
      .then((d) => {
        state.teamRun = d.run || null;
        teamStageHidden = false;
        teamStageTraceOpen = false;
        closeTeamWorkbench();
        state.teamChat = true;
        state.entries = d.entries || [];
        if (d.chat_id) state.chatId = d.chat_id;
        if (d.chats) setChats(d.chats);
        if (d.session) setSession(d.session);
        if (d.meter) setMeter(d.meter);
        setGenerating(false);
        renderTranscript(state.entries);
        activate("team");
        renderTeamRun();
        renderTeamChrome();
        refreshTeam();
        if (d.run && d.run.last_error) setStatus("team started", d.run.last_error);
      })
      .catch(showError);
  }

  function sendTeamPrompt() {
    if (!state.teamChat) {
      startTeam();
      return;
    }
    const text = teamDraft ? teamDraft.value.trim() : "";
    if (!text) return;
    if (teamDraft) {
      teamDraft.value = "";
      teamDraft.style.height = "";
    }
    const run = state.teamRun;
    const active = !!(run && (run.status === "running" || run.status === "planning"));
    if (run && active) {
      ipc("team_steer", { text })
        .then((d) => {
          state.teamRun = d.run || run;
          renderTeamRun();
          setStatus("steering queued", "the next team task will read it");
        })
        .catch(showError);
      renderTeamChrome();
      return;
    }
    sendPrompt(text, true);
    renderTeamChrome();
  }

  function refreshTeam() {
    if (!teamPageVisible()) return;
    refreshTeamRun();
    if (teamWorkbenchOpen) loadTeamWorkbench();
    ipc("subagents")
      .then((data) => {
        const members = data.children || [];
        const signature = members
          .map((m) =>
            [m.id, m.agent, m.status, m.description, m.model || "", m.port || 0, (m.report || "").length].join(":")
          )
          .join("|");
        state.team = members;
        if (signature !== teamSignature) {
          teamSignature = signature;
          renderTeam();
          renderTeamBoard();
        }
        renderTeamStage();
        renderTeamChrome();
      })
      .catch(() => {});
  }

  function renderTeam() {
    if (!teamList) return;
    const members = state.team || [];
    if (teamCount) teamCount.textContent = `${members.length} agent(s)`;
    teamList.replaceChildren();
    if (!members.length) {
      const empty = document.createElement("div");
      empty.className = "file-row";
      empty.textContent = "no team yet · type /team <goal> to start one";
      teamList.append(empty);
    }
    for (const member of members) {
      const row = document.createElement("button");
      row.className = "file-row" + (member.id === teamMemberId ? " is-active" : "");
      const age = member.age ? ` · ${member.age}s` : "";
      const model = member.model ? ` · ${member.model}:${member.port || ""}` : "";
      const tokens = member.total_tokens
        ? ` · ${member.total_tokens} tok${member.rounds ? `/${member.rounds}r` : ""}`
        : "";
      row.textContent = `${member.status} · ${member.agent} · ${member.description}${age}${model}${tokens}`;
      row.title = `${member.prompt || member.description}${model}${
        member.total_tokens
          ? `\nin ${member.prompt_tokens || 0} · out ${member.completion_tokens || 0}`
          : ""
      }`;
      row.addEventListener("click", () => selectTeamMember(member.id));
      teamList.append(row);
    }
    const selected = teamMember(teamMemberId);
    for (const [id, key] of [
      ["#team-cancel", "can_cancel"],
      ["#team-diff", "can_diff"],
      ["#team-apply", "can_apply"],
    ]) {
      const button = $(id);
      if (button) button.disabled = !(selected && selected[key]);
    }
  }

  function renderTeamBoard() {
    if (!teamBoard || !teamBoardList) return;
    const members = state.team || [];
    const show = state.teamChat || members.length > 0;
    teamBoard.hidden = !show;
    if (!show) return;
    const running = members.filter((member) => member.status === "running").length;
    const done = members.filter((member) => member.status === "done").length;
    if (teamBoardCount) {
      teamBoardCount.textContent = `${members.length} member(s) · ${running} running · ${done} done`;
    }
    teamBoardList.replaceChildren();
    if (!members.length) {
      const empty = document.createElement("div");
      empty.className = "meta";
      empty.textContent = "team is starting…";
      teamBoardList.append(empty);
      return;
    }
    for (const member of members) {
      const card = document.createElement("div");
      card.className = "team-card";
      card.dataset.status = member.status || "";
      const role = document.createElement("div");
      role.className = "role";
      role.textContent = `${member.agent} · ${member.description}`;
      const status = document.createElement("div");
      status.className = "meta";
      const age = member.age ? ` · ${member.age}s` : "";
      const model = member.model ? ` · ${member.model}:${member.port || ""}` : "";
      const tokens = member.total_tokens
        ? ` · ${member.total_tokens} tok${member.rounds ? `/${member.rounds}r` : ""}`
        : "";
      status.textContent = `${member.status}${age}${model}${tokens}`;
      card.append(role, status);
      const detail = String(member.report || "").trim().split("\n")[0];
      if (detail) {
        const line = document.createElement("div");
        line.className = "meta";
        line.textContent = detail.slice(0, 180);
        card.append(line);
      }
      teamBoardList.append(card);
    }
  }

  function selectTeamMember(id) {
    teamMemberId = id;
    renderTeam();
    ipc("subagent_transcript", { id })
      .then((data) => {
        const member = teamMember(id);
        if (teamTitle) teamTitle.textContent = `${member ? member.description : id} · ${data.status || ""}`;
        if (teamBody) {
          let text = "";
          if (data.worktree) text += `worktree: ${data.worktree}\n`;
          text += `\n${data.report || "(no report yet)"}\n\n--- transcript ---\n`;
          for (const m of data.messages || []) {
            const role = m.subagent ? "subagent" : m.role;
            text += `\n[${role}]\n${m.content || ""}\n`;
            if (m.reasoning) text += `(reasoning) ${m.reasoning}\n`;
          }
          teamBody.textContent = text;
        }
      })
      .catch(showError);
  }

  $("#team-refresh")?.addEventListener("click", refreshTeam);
  $("#team-stage-trace")?.addEventListener("click", () => {
    teamStageTraceOpen = !teamStageTraceOpen;
    if (teamStageTraceOpen) {
      teamReplayIndex = -1;
      loadTeamTimeline();
    }
    renderTeamStage();
  });
  $("#team-stage-toggle")?.addEventListener("click", () => {
    teamStageHidden = !teamStageHidden;
    renderTeamRun();
  });
  $("#team-drawer-close")?.addEventListener("click", closeTeamTaskDrawer);
  teamReplayRange?.addEventListener("input", () => {
    setReplayIndex(Number(teamReplayRange.value || 0));
  });
  teamReplayPlay?.addEventListener("click", toggleReplay);
  $("#team-workbench-toggle")?.addEventListener("click", () => {
    if (teamWorkbenchOpen) {
      closeTeamWorkbench();
    } else {
      openTeamWorkbench();
    }
  });
  $("#team-wb-close")?.addEventListener("click", closeTeamWorkbench);
  $("#team-wb-refresh")?.addEventListener("click", loadTeamWorkbench);
  $("#team-wb-replay")?.addEventListener("click", replayTeamWorkbench);
  $("#team-wb-export")?.addEventListener("click", exportTeamWorkbench);
  $("#team-cancel")?.addEventListener("click", () => {
    if (!teamMemberId) return;
    ipc("subagent_cancel", { id: teamMemberId })
      .then(() => refreshTeam())
      .catch(showError);
  });
  $("#team-diff")?.addEventListener("click", () => {
    if (!teamMemberId) return;
    ipc("worktree_diff", { id: teamMemberId })
      .then((data) => {
        if (teamTitle) teamTitle.textContent = "worktree diff";
        if (teamBody) teamBody.textContent = `${data.status || ""}\n\n${data.patch || "(no changes)"}`;
      })
      .catch(showError);
  });
  $("#team-apply")?.addEventListener("click", () => {
    if (!teamMemberId) return;
    if (!confirm("Apply this worktree to the main tree? The main tree must be clean.")) return;
    ipc("worktree_apply", { id: teamMemberId })
      .then((data) => {
        if (teamBody) teamBody.textContent = `${data.status || ""}\n\n${data.patch || ""}`;
        refreshTeam();
      })
      .catch(showError);
  });
  $("#team-start-btn")?.addEventListener("click", startTeam);
  $("#team-new")?.addEventListener("click", () => {
    if (
      state.teamRun &&
      (state.teamRun.status === "running" || state.teamRun.status === "planning")
    ) {
      setStatus("stop the running team first", "pause or stop it before starting a new chat");
      return;
    }
    ipc("new_chat")
      .then((d) => {
        state.entries = d.entries || [];
        state.teamRun = null;
        state.teamChat = false;
        teamStageHidden = false;
        teamStageTraceOpen = false;
        closeTeamWorkbench();
        draft.value = "";
        setPending(null);
        setGenerating(false);
        renderTranscript(state.entries);
        setSession(d.session);
        setMeter(d.meter);
        setLastCompaction(null);
        setChats(state.chats);
        onServer(d.server);
        activate("team");
        renderTeamRun();
        renderTeamChrome();
        teamGoal?.focus();
      })
      .catch(showError);
  });
  teamGoal?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      startTeam();
    }
  });
  $("#team-send")?.addEventListener("click", sendTeamPrompt);
  teamDraft?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      sendTeamPrompt();
    }
  });
  teamDraft?.addEventListener("input", () => {
    teamDraft.style.height = "";
    teamDraft.style.height = `${Math.min(160, Math.max(40, teamDraft.scrollHeight))}px`;
    renderTeamChrome();
  });
  teamDraft?.addEventListener("blur", renderTeamChrome);
  $("#team-stop")?.addEventListener("click", () => {
    if (!state.teamChat) return;
    state.stopping = true;
    paintClock();
    setStatus("stopping team", "waiting for the team to end the current task");
    renderTeamChrome();
    const cmd = state.teamRun ? "team_stop" : "stop";
    ipc(cmd)
      .then((d) => {
        if (d && d.run) state.teamRun = d.run;
        renderTeamRun();
        refreshTeam();
      })
      .catch(showError)
      .finally(() => {
        state.stopping = false;
        renderTeamChrome();
      });
  });

  teamPause?.addEventListener("click", () => {
    if (!state.teamRun) return;
    ipc("team_pause")
      .then((d) => {
        state.teamRun = d.run || state.teamRun;
        renderTeamRun();
        renderTeamChrome();
        setStatus("team paused", "resume when ready");
      })
      .catch(showError);
  });

  function conflictPrompt(run) {
    const conflict = run.conflict || {};
    const files =
      (conflict.files || []).join(", ") ||
      (conflict.diff || []).map((entry) => entry.file).join(", ") ||
      "the conflicted files";
    return [
      `The team run "${run.goal}" is blocked on a patch conflict in ${run.workspace}.`,
      `Task: ${conflict.title || conflict.task}.`,
      `The main tree has conflict markers in: ${files}.`,
      "Read those files and resolve every <<<<<<<, =======, >>>>>>> block. Preserve the intent of both sides; do not pick one side blindly.",
      "Edit the files in the main tree. Do not run git commit or git merge, and do not delete the files.",
      'When no markers remain, say "ready to commit" so I can press Commit resolved on the Team tab.',
    ].join("\n");
  }

  function openConflictPrompt(run) {
    if (!draft) return;
    draft.value = conflictPrompt(run);
    activate("chat");
    draft.focus();
    setStatus(
      "conflict prompt ready",
      "review it, then send to let the chat model resolve the markers"
    );
  }

  function askModelForConflict(run) {
    if (!run || !run.conflict) return;
    if (run.conflict.markers) {
      openConflictPrompt(run);
      return;
    }
    ipc("team_conflict_apply", { id: run.id, strategy: "markers" })
      .then((d) => {
        state.teamRun = d.run || state.teamRun;
        renderTeamRun();
        renderTeamChrome();
        openConflictPrompt(state.teamRun || run);
      })
      .catch(showError);
  }

  teamConflict?.querySelectorAll("[data-conflict]").forEach((button) => {
    button.addEventListener("click", () => {
      const run = state.teamRun;
      if (!run || !run.conflict) return;
      const action = button.dataset.conflict;
      if (action === "model") {
        askModelForConflict(run);
        return;
      }
      const call =
        action === "discard"
          ? ipc("team_conflict_discard", { id: run.id })
          : action === "commit"
            ? ipc("team_conflict_commit", { id: run.id })
            : ipc("team_conflict_apply", { id: run.id, strategy: action });
      call
        .then((d) => {
          state.teamRun = d.run || state.teamRun;
          setStatus(
            d.markers ? "conflict markers written" : "conflict resolved",
            d.detail || (d.commit ? `commit ${d.commit}` : "")
          );
          renderTeamRun();
          renderTeamChrome();
        })
        .catch(showError);
    });
  });

  teamResume?.addEventListener("click", () => {
    if (!state.teamRun) return;
    ipc("team_resume")
      .then((d) => {
        state.teamRun = d.run || state.teamRun;
        renderTeamRun();
        renderTeamChrome();
        setStatus("team resumed", "");
        refreshTeam();
      })
      .catch(showError);
  });

  function scheduleTeamRefresh() {
    window.clearTimeout(teamRefreshTimer);
    teamRefreshTimer = window.setTimeout(() => {
      if (teamPageVisible() && state.teamChat) refreshTeam();
      scheduleTeamRefresh();
    }, state.teamChat ? 2000 : 5000);
  }
  scheduleTeamRefresh();

  $("#agent-cancel")?.addEventListener("click", () => {
    if (!state.agentId) return;
    ipc("subagent_cancel", { id: state.agentId })
      .then(() => refreshAgents())
      .catch(showError);
  });
  $("#agent-diff")?.addEventListener("click", () => {
    if (!state.agentId) return;
    ipc("worktree_diff", { id: state.agentId })
      .then((data) => {
        state.agentView = "diff";
        const title = $("#agent-title");
        if (title) title.textContent = "worktree diff";
        const body = $("#agent-body");
        if (body) body.textContent = `${data.status || ""}\n\n${data.patch || "(no changes)"}`;
      })
      .catch(showError);
  });
  $("#agent-apply")?.addEventListener("click", () => {
    if (!state.agentId) return;
    if (!confirm("Apply this worktree to the main tree? The main tree must be clean.")) return;
    ipc("worktree_apply", { id: state.agentId })
      .then((data) => {
        alert(data.message || "applied");
        state.agentView = "transcript";
        refreshAgents();
      })
      .catch(showError);
  });
  $("#agent-remove")?.addEventListener("click", () => {
    if (!state.agentId) return;
    if (!confirm("Remove this worktree? Unapplied changes are lost.")) return;
    ipc("worktree_remove", { id: state.agentId })
      .then((data) => {
        alert(data.message || "removed");
        state.agentView = "transcript";
        refreshAgents();
      })
      .catch(showError);
  });
  setInterval(() => {
    if (sidePanel && !sidePanel.hidden && state.panelTab === "agents") refreshAgents();
  }, 2500);

  // --------------------------------------------------------------- mobile
  let mobileTimer = 0;
  let mobileLastShot = "";
  function mobileSerial() {
    const select = $("#mobile-device");
    return select && select.value ? select.value : "";
  }
  function renderMobileDevices(devices) {
    const select = $("#mobile-device");
    if (!select) return;
    const old = select.value;
    select.replaceChildren();
    for (const d of devices || []) {
      const option = document.createElement("option");
      option.value = d.serial;
      option.textContent = `${d.serial} · ${d.state} · ${d.model || d.device || "device"}`;
      select.append(option);
    }
    if (!devices || !devices.length) {
      const option = document.createElement("option");
      option.value = "";
      option.textContent = "no device";
      select.append(option);
    }
    if (old && [...select.options].some((o) => o.value === old)) select.value = old;
  }
  function setMobileShot(name) {
    const image = $("#mobile-shot-img");
    if (!image) return;
    if (!name) {
      image.hidden = true;
      image.removeAttribute("src");
      return;
    }
    image.alt = "device screenshot";
    ipc("mobile_image", { path: name })
      .then((d) => {
        image.src = `data:image/png;base64,${d.b64}`;
        image.hidden = false;
      })
      .catch(showError);
  }
  function refreshMobile() {
    if (!sidePanel || sidePanel.hidden || state.panelTab !== "mobile") return;
    ipc("mobile_info")
      .then((d) => {
        renderMobileDevices(d.devices || []);
        const summary = $("#mobile-summary");
        if (summary) {
          const n = (d.devices || []).length;
          summary.textContent = `${d.label || d.kind} · ${n} device(s)`;
        }
        $("#mobile-body").textContent = [
          `kind: ${d.kind} (${d.label})`,
          `root: ${d.root}`,
          `sdk: ${d.android_sdk || "(not found)"}`,
          `adb: ${d.adb || "(not found)"}`,
          `emulator: ${d.emulator || "(not found)"}`,
          `flutter: ${d.flutter}  java: ${d.java}`,
          `gradlew: ${d.gradlew || "(none)"}  module: ${d.module || "(none)"}`,
          `package: ${d.package || "(none)"}`,
          `activity: ${d.activity || "(none)"}`,
          `apk: ${d.apk || "(none)"}`,
          ...(d.devices || []).map(
            (x) => `device: ${x.serial} ${x.state} ${x.model || ""}`,
          ),
        ].join("\n");
      })
      .catch((e) => {
        const body = $("#mobile-body");
        if (body) body.textContent = e.message;
      });
    clearTimeout(mobileTimer);
    mobileTimer = setTimeout(refreshMobile, 2500);
  }
  function mobileRun(cmd, args) {
    return ipc(cmd, args).then((d) => {
      const body = $("#mobile-body");
      if (body) body.textContent = d.message || d.text || JSON.stringify(d, null, 2);
      refreshMobile();
    }).catch(showError);
  }
  $("#mobile-refresh")?.addEventListener("click", refreshMobile);
  $("#mobile-build")?.addEventListener("click", () => {
    mobileRun("mobile_build", { variant: $("#mobile-variant")?.value || "debug" });
  });
  $("#mobile-install")?.addEventListener("click", () => {
    mobileRun("mobile_install", { serial: mobileSerial() });
  });
  $("#mobile-launch")?.addEventListener("click", () => {
    ipc("mobile_info").then((d) => {
      if (!d.package) return showError(new Error("no package detected"));
      mobileRun("mobile_launch", { serial: mobileSerial(), package: d.package, activity: d.activity });
    }).catch(showError);
  });
  $("#mobile-logs")?.addEventListener("click", () => {
    mobileRun("mobile_logs", { serial: mobileSerial(), filter: "", crash: false });
  });
    $("#mobile-shot")?.addEventListener("click", () => {
    ipc("mobile_screenshot", { serial: mobileSerial() })
      .then((d) => {
        mobileLastShot = d.shot || "";
        setMobileShot(mobileLastShot);
      })
      .catch(showError);
  });
  $("#mobile-review")?.addEventListener("click", () => {
    if (!mobileLastShot) return showError(new Error("take a screenshot first"));
    const draft = $("#draft");
    draft.value = `Review the attached mobile screenshot. Use task(agent="review", images=["${mobileLastShot}"]) and report VERDICT. `;
    draft.dispatchEvent(new Event("input"));
    draft.focus();
  });

  // --------------------------------------------------------- processes
  let processTimer = 0;
  function renderProcesses() {
    const list = $("#processes-list");
    if (!list) return;
    const count = $("#processes-count");
    if (count) count.textContent = `${state.processes.length} process(es)`;
    list.replaceChildren();
    if (!state.processes.length) {
      const empty = document.createElement("div");
      empty.className = "file-row";
      empty.textContent = "no managed processes";
      list.append(empty);
      return;
    }
    for (const p of state.processes) {
      const row = document.createElement("button");
      row.className = "file-row" + (p.name === state.processName ? " is-active" : "");
      row.textContent = `${p.name} · ${p.status} · ${p.pid} · ${p.age}s`;
      row.title = p.command;
      row.addEventListener("click", () => selectProcess(p.name));
      list.append(row);
    }
  }
  function loadProcessLogs(name) {
    return ipc("process_logs", { name, tail: 200 })
      .then((d) => {
        const title = $("#process-title");
        if (title) title.textContent = name;
        const log = $("#process-log");
        if (log) log.textContent = d.text || "(no output)";
      })
      .catch(showError);
  }
  function selectProcess(name) {
    state.processName = name;
    renderProcesses();
    loadProcessLogs(name);
  }
  function refreshProcesses() {
    if (!sidePanel || sidePanel.hidden || state.panelTab !== "processes") return;
    ipc("processes")
      .then((d) => {
        state.processes = d.items || [];
        if (!state.processes.some((p) => p.name === state.processName)) {
          state.processName = state.processes[0]?.name || "";
        }
        renderProcesses();
        if (state.processName) loadProcessLogs(state.processName);
      })
      .catch(showError);
    clearTimeout(processTimer);
    processTimer = setTimeout(refreshProcesses, 2500);
  }
  $("#processes-refresh")?.addEventListener("click", refreshProcesses);
  $("#processes-stop-all")?.addEventListener("click", () => {
    ipc("process_stop", { all: true })
      .then(() => refreshProcesses())
      .catch(showError);
  });
  $("#process-stop")?.addEventListener("click", () => {
    if (!state.processName) return;
    ipc("process_stop", { name: state.processName })
      .then(() => refreshProcesses())
      .catch(showError);
  });

  // ------------------------------------------------------- command palette
  const paletteActions = [
    { label: "New chat", key: "Ctrl+N", run: () => newChat() },
    { label: "Focus chat", key: "Ctrl+L", run: () => { activate("chat"); $("#draft").focus(); } },
    { label: "Browser panel", key: "Ctrl+Alt+B", run: () => openPanel("browser") },
    { label: "Files panel", key: "Ctrl+Alt+F", run: () => openPanel("files") },
    { label: "Network panel", key: "Ctrl+Alt+N", run: () => openPanel("network") },
    { label: "Agents panel", key: "Ctrl+Alt+A", run: () => openPanel("agents") },
    { label: "Mobile panel", key: "Ctrl+Alt+M", run: () => openPanel("mobile") },
    { label: "Processes panel", key: "Ctrl+Alt+P", run: () => openPanel("processes") },
    { label: "Close split panel", key: "Esc", run: closePanel },
    { label: "Focus chat", key: "Ctrl+1", run: () => { activate("chat"); $("#draft").focus(); } },
  ];
  let paletteMatches = paletteActions;
  let paletteIndex = 0;

  function renderPalette(query) {
    const q = String(query || "").toLowerCase();
    paletteMatches = paletteActions.filter((item) => item.label.toLowerCase().includes(q));
    paletteIndex = 0;
    const list = $("#palette-list");
    list.replaceChildren();
    for (const [i, item] of paletteMatches.entries()) {
      const row = document.createElement("div");
      row.className = "palette-row" + (i === 0 ? " is-active" : "");
      row.setAttribute("role", "option");
      const label = document.createElement("span");
      label.textContent = item.label;
      const key = document.createElement("span");
      key.className = "key";
      key.textContent = item.key;
      row.append(label, key);
      row.addEventListener("click", () => runPaletteItem(item));
      list.append(row);
    }
  }

  function movePalette(delta) {
    if (!paletteMatches.length) return;
    paletteIndex = (paletteIndex + delta + paletteMatches.length) % paletteMatches.length;
    [...$$("#palette-list .palette-row")].forEach((row, i) => {
      row.classList.toggle("is-active", i === paletteIndex);
    });
  }

  function runPaletteItem(item) {
    $("#palette").hidden = true;
    if (item) item.run();
    restoreBrowser();
  }

  function openPalette() {
    suppressBrowser();
    $("#palette").hidden = false;
    $("#palette-input").value = "";
    renderPalette("");
    $("#palette-input").focus();
  }

  function closePalette() {
    $("#palette").hidden = true;
    restoreBrowser();
  }

  $("#palette-input")?.addEventListener("input", (event) => renderPalette(event.target.value));
  $("#palette-input")?.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      movePalette(1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      movePalette(-1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      runPaletteItem(paletteMatches[paletteIndex]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closePalette();
    }
  });
  $("#palette")?.addEventListener("click", (event) => {
    if (event.target === $("#palette")) closePalette();
  });

  // --------------------------------------------------------------- cat
  // The generated clips are 148x108 text grids at 12.5 fps, played in the
  // empty-state stage. cat.js (the original 74x54 art) is the fallback if the
  // clip module is missing. Each clip is real text, not an image.
  const ART = window.CAT;
  const CLIPS = window.CAT_CLIPS;
  const cat = $("#cat");
  const catNext = $("#cat-next");
  const stage = cat ? cat.parentElement : null;
  const transcript = $("#transcript");

  const firstClip = CLIPS && (CLIPS.sit || CLIPS.loop || CLIPS.idle);
  const hasClips = !!(
    firstClip &&
    Array.isArray(firstClip.frames) &&
    firstClip.frames.length
  );
  const hasBehavior = !!(CLIPS && CLIPS.sit && (CLIPS.play || CLIPS.groom || CLIPS.look));
  const COLS = hasClips ? firstClip.cols : 74;
  const ROWS = hasClips ? firstClip.rows : 54;
  const ADVANCE = 0.6; // Cascadia Mono advance / em
  const LINE = 1.2; // natural line height

  let painted = "";

  // fallback: the original five-variant idle
  let tick = 0;
  function artAt(t) {
    if (t >= 66 && t <= 73) return ART["ear-left"];
    if (t >= 78 && t <= 85) return ART["ear-right"];
    if ((t >= 150 && t <= 164) || (t >= 170 && t <= 184)) return ART.blink;
    if (t >= 200 && t <= 259) return ART.whisk;
    return ART.idle;
  }

  function paint() {
    tick = (tick + 1) % 300;
    const art = artAt(tick);
    if (art !== painted) {
      cat.textContent = art;
      painted = art;
    }
  }

  // --- clip layers: two <pre>s, one fading into the other on a pose change
  const layers = [cat, catNext].filter(Boolean);
  let active = 0;
  let clip = null;
  let clipIndex = 0;
  let clipDir = 1;
  let clipAcc = 0;
  let clipLoop = true;
  let clipPingPong = false;
  let clipDone = null;
  let fontPx = 8;
  let bodyX = 0;
  let bodyY = 0;
  let walkRaf = 0;
  let sitTimer = 0;

  const layer = () => layers[active];
  const other = () => layers[1 - active];

  function bodyOf(c) {
    const b = c && c.body;
    return b && b.w ? b : { x: 0, y: 0, w: c.cols, h: c.rows };
  }

  function paintClip() {
    if (!clip) return;
    const el = layer();
    if (!el) return;
    const art = clip.frames[clipIndex] || "";
    if (art !== painted) {
      el.textContent = art;
      painted = art;
    }
  }

  function place() {
    if (!stage || !clip) return;
    const b = bodyOf(clip);
    const el = layer();
    if (!el) return;
    const x = bodyX - (b.x + b.w / 2) * fontPx * ADVANCE;
    const y = bodyY - (b.y + b.h / 2) * fontPx * LINE;
    el.style.transform = `translate(${x}px, ${y}px)`;
  }

  function showClip(name, opts = {}) {
    const c = CLIPS && CLIPS[name];
    if (!c || !Array.isArray(c.frames) || !c.frames.length) return false;
    const incoming = other();
    const outgoing = layer();
    if (incoming) {
      incoming.textContent = c.frames[0];
      incoming.style.opacity = "1";
    }
    if (outgoing) outgoing.style.opacity = "0";
    if (incoming) active = 1 - active;
    clip = c;
    clipIndex = 0;
    clipDir = 1;
    clipAcc = 0;
    clipLoop = !!opts.loop;
    clipPingPong = !!opts.pingpong;
    clipDone = opts.done || null;
    painted = "";
    place();
    paintClip();
    return true;
  }

  function clipTick() {
    if (!clip) return;
    clipAcc += 33;
    const frameMs = 1000 / (clip.fps || 12.5);
    while (clipAcc >= frameMs) {
      clipAcc -= frameMs;
      clipIndex += clipDir;
      if (clipPingPong && clipLoop) {
        if (clipIndex >= clip.frames.length) {
          clipIndex = Math.max(0, clip.frames.length - 2);
          clipDir = -1;
        } else if (clipIndex < 0) {
          clipIndex = Math.min(1, clip.frames.length - 1);
          clipDir = 1;
        }
      } else if (clipIndex >= clip.frames.length) {
        if (clipLoop) {
          clipIndex = 0;
        } else {
          clipIndex = clip.frames.length - 1;
          paintClip();
          const done = clipDone;
          clip = null;
          clipDone = null;
          if (done) done();
          return;
        }
      }
    }
    paintClip();
    place();
  }

  function bounds() {
    const w = stage.clientWidth;
    const h = stage.clientHeight;
    const b = clip ? bodyOf(clip) : { w: COLS, h: ROWS };
    const halfW = (b.w * fontPx * ADVANCE) / 2;
    const halfH = (b.h * fontPx * LINE) / 2;
    return {
      w,
      h,
      minX: halfW + 10,
      maxX: w - halfW - 10,
      minY: halfH + 10,
      maxY: h - halfH - 10,
    };
  }

  function fitCat() {
    if (!cat || !stage || stage.hidden) return;
    const w = stage.clientWidth;
    const h = stage.clientHeight;
    if (!w || !h) return;
    const clipList = CLIPS ? Object.values(CLIPS).filter((c) => c && c.frames && c.frames.length) : [];
    let maxW = COLS;
    let maxH = ROWS;
    if (clipList.length) {
      maxW = 0;
      maxH = 0;
      for (const c of clipList) {
        const b = bodyOf(c);
        maxW = Math.max(maxW, b.w);
        maxH = Math.max(maxH, b.h);
      }
    }
    const byH = (h * 0.90) / (maxH * LINE);
    const byW = (w * 0.90) / (maxW * ADVANCE);
    const max = hasClips ? 10 : 16;
    const min = hasClips ? 4 : 6;
    fontPx = Math.max(min, Math.min(max, byH, byW));
    cat.style.fontSize = `${fontPx}px`;
    if (catNext) catNext.style.fontSize = `${fontPx}px`;

    const b = bounds();
    bodyX = Math.max(b.minX, Math.min(b.maxX, bodyX || w / 2));
    bodyY = Math.max(b.minY, Math.min(b.maxY, bodyY || h / 2));

    for (const el of layers) {
      const bb = clip ? bodyOf(clip) : { x: 0, y: 0, w: COLS, h: ROWS };
      el.style.transform = `translate(${bodyX - (bb.x + bb.w / 2) * fontPx * ADVANCE}px, ${bodyY - (bb.y + bb.h / 2) * fontPx * LINE}px)`;
    }
  }

  function walkTo(target, ms) {
    const x0 = bodyX;
    const t0 = performance.now();
    cancelAnimationFrame(walkRaf);
    const step = () => {
      const t = Math.min(1, (performance.now() - t0) / ms);
      bodyX = x0 + (target - x0) * t;
      place();
      if (t < 1) walkRaf = requestAnimationFrame(step);
    };
    walkRaf = requestAnimationFrame(step);
  }

  function settle(ms) {
    clearTimeout(sitTimer);
    showClip("sit", { loop: true, pingpong: true });
    sitTimer = setTimeout(next, ms);
  }

  function doPlay() {
    showClip("play", { loop: false, done: () => settle(4500 + Math.random() * 4000) });
  }

  function doWalk() {
    const c = CLIPS.walk;
    if (!c) return settle(4000);
    const dur = (c.frames.length / (c.fps || 12.5)) * 1000;
    const b = bounds();
    const span = Math.max(0, b.maxX - b.minX);
    let target = bodyX + (Math.random() < 0.5 ? -1 : 1) * (0.25 + Math.random() * 0.45) * span;
    target = Math.max(b.minX, Math.min(b.maxX, target));
    showClip("walk", { loop: false, done: () => settle(4500 + Math.random() * 5000) });
    walkTo(target, dur);
  }

  function next() {
    if (!hasBehavior) return;
    const actions = ["play", "groom", "look"].filter((n) => CLIPS[n]);
    if (actions.length && Math.random() < 0.65) {
      const name = actions[Math.floor(Math.random() * actions.length)];
      showClip(name, {
        loop: false,
        done: () => showClip("sit", { loop: false, done: next }),
      });
    } else {
      showClip("sit", { loop: false, done: next });
    }
  }

  function startCat() {
    if (!hasClips || !cat) return;
    for (const el of layers) {
      el.style.opacity = "1";
      el.style.transition = "opacity 0ms linear";
    }
    if (layers[1]) layers[1].style.opacity = "0";
    fitCat();
    bodyX = stage.clientWidth / 2;
    bodyY = stage.clientHeight / 2;
    addEventListener("resize", fitCat);
    if (stage && window.ResizeObserver) new ResizeObserver(fitCat).observe(stage);
    setInterval(() => {
      if (chatPageVisible()) clipTick();
    }, 33);
    requestAnimationFrame(fitCat);

    if (hasBehavior) {
      showClip("sit", { loop: false, done: next });
    } else if (CLIPS.loop) {
      showClip("loop", { loop: true });
    } else {
      showClip("sit", { loop: true, pingpong: true });
    }
  }

  if (cat && hasClips) {
    startCat();
  } else if (ART && cat) {
    cat.textContent = ART.idle;
    painted = ART.idle;
    fitCat();
    setInterval(() => {
      if (chatPageVisible()) paint();
    }, 33);
    addEventListener("resize", fitCat);
  }

  // --------------------------------------------------------------- transcript
  function roleLabel(role) {
    if (role === "you") return "you>";
    if (role === "subagent") return "subagent>";
    if (role === "web") return "src>";
    if (role === "hub") return "hub>";
    if (role === "torrents") return "torrents>";
    return "edge>";
  }

  function copyText(button, text) {
    const done = () => {
      button.textContent = "copied";
      setTimeout(() => { button.textContent = "copy"; }, 1200);
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done).catch(() => {});
      return;
    }
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.append(area);
    area.select();
    try { document.execCommand("copy"); done(); } catch {}
    area.remove();
  }

  function codeBlock(lang, code) {
    const box = document.createElement("div");
    box.className = "code-block";
    const head = document.createElement("div");
    head.className = "code-head";
    const label = document.createElement("span");
    label.textContent = lang || "code";
    const copy = document.createElement("button");
    copy.type = "button";
    copy.className = "copy";
    copy.textContent = "copy";
    copy.addEventListener("click", () => copyText(copy, code));
    head.append(label, copy);
    const pre = document.createElement("pre");
    const body = document.createElement("code");
    body.textContent = code;
    pre.append(body);
    box.append(head, pre);
    return box;
  }

  function renderBody(el, text) {
    el.replaceChildren();
    const fence = /```([^\n`]*)\n([\s\S]*?)```/g;
    let last = 0;
    let match;
    let found = false;
    while ((match = fence.exec(text))) {
      found = true;
      if (match.index > last) el.append(document.createTextNode(text.slice(last, match.index)));
      el.append(codeBlock(match[1].trim(), match[2]));
      last = fence.lastIndex;
    }
    if (!found) {
      el.textContent = text;
      return;
    }
    if (last < text.length) el.append(document.createTextNode(text.slice(last)));
  }

  function diffLines(text) {
    const pre = document.createElement("pre");
    pre.className = "diff";
    for (const line of text.split("\n")) {
      const span = document.createElement("span");
      if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("diff ")) {
        span.className = "meta";
      } else if (line.startsWith("@@")) {
        span.className = "hunk";
      } else if (line.startsWith("+")) {
        span.className = "add";
      } else if (line.startsWith("-")) {
        span.className = "del";
      }
      span.textContent = line + "\n";
      pre.append(span);
    }
    return pre;
  }

  function toolCard(tool) {
    const card = document.createElement("details");
    const isQuality = tool.name === "quality_report";
    let verdict = "";
    if (isQuality && tool.result) {
      const match = /quality_report: (PASS|FAIL|INCOMPLETE)/.exec(tool.result);
      if (match) verdict = match[1];
    }
    card.className = "tool-card" + (tool.running || tool.ok ? "" : " is-bad") + (isQuality ? " quality-card" : "");
    if (verdict) card.classList.add("is-" + verdict.toLowerCase());
    card.dataset.toolId = tool.id;
    const isDiff = /patch|create_file/.test(tool.name) || /^--- /m.test(tool.result || "");
    if (tool.running || isDiff || isQuality || tool.name === "browser_screenshot") card.open = true;
    const summary = document.createElement("summary");
    const name = document.createElement("span");
    name.className = "tool-name";
    name.textContent = isQuality ? "quality report" : tool.name;
    const state = document.createElement("span");
    state.className = "tool-state";
    state.textContent = tool.running ? "running" : verdict || (tool.ok ? "done" : "failed");
    summary.append(name, state);
    const openPath = window.__ps.toolFilePath?.(tool) || "";
    if (openPath && !tool.running) {
      const open = document.createElement("button");
      open.className = "panel-icon tool-open";
      open.textContent = "open";
      open.title = `Open ${openPath} in the Code tab`;
      open.addEventListener("click", (event) => {
        event.preventDefault();
        event.stopPropagation();
        window.__ps.openCodeFile?.(openPath, { pin: true });
      });
      summary.append(open);
      const result = tool.result || "";
      if (/^--- /m.test(result) || /^\+\+\+ /m.test(result) || /^diff --git /m.test(result)) {
        const diff = document.createElement("button");
        diff.className = "panel-icon tool-diff";
        diff.textContent = "diff";
        diff.title = `View the diff for ${openPath}`;
        diff.addEventListener("click", (event) => {
          event.preventDefault();
          event.stopPropagation();
          window.__ps.showCodeDiff?.(openPath, result);
        });
        summary.append(diff);
      }
    }
    if (tool.running) {
      const stop = document.createElement("button");
      stop.className = "panel-icon tool-stop";
      stop.textContent = "stop";
      stop.title = "Stop the running command and this turn";
      stop.addEventListener("click", (event) => {
        event.preventDefault();
        event.stopPropagation();
        stop.disabled = true;
        stop.textContent = "stopping";
        ipc("stop").catch(showError);
      });
      summary.append(stop);
    }
    card.append(summary);
    if (tool.args) {
      const args = document.createElement("pre");
      args.textContent = tool.args;
      card.append(args);
    }
    if (tool.result) {
      card.append(isDiff ? diffLines(tool.result) : Object.assign(document.createElement("pre"), { className: "tool-result", textContent: tool.result }));
      if (tool.name === "browser_screenshot") {
        const match = /saved:\s*(.+?)\s+\(\d+\s+bytes\)/.exec(tool.result);
        if (match) {
          const image = document.createElement("img");
          image.className = "tool-shot";
          image.alt = "browser screenshot";
          card.append(image);
          ipc("browser_image", { path: match[1] })
            .then((data) => {
              image.src = "data:image/png;base64," + data.b64;
            })
            .catch(() => image.remove());
        }
      }
      if (isQuality) {
        const match = /desktop 1440x900: (.+?); mobile 375x800: (.+?)(?:\n|$)/.exec(tool.result);
        if (match) {
          const row = document.createElement("div");
          row.className = "quality-shots";
          for (const path of [match[1], match[2]]) {
            const image = document.createElement("img");
            image.alt = "quality screenshot";
            row.append(image);
            ipc("browser_image", { path })
              .then((data) => {
                image.src = "data:image/png;base64," + data.b64;
              })
              .catch(() => image.remove());
          }
          card.append(row);
        }
      }
    }
    return card;
  }

  function renderTools(container, tools) {
    container.replaceChildren();
    for (const tool of tools || []) container.append(toolCard(tool));
  }

  function onTool(data) {
    if (!data || !data.tool) return;
    if (/^browser_/.test(data.tool.name)) {
      const active = !!data.tool.running;
      browserStatus(
        active
          ? `agent: ${data.tool.name} ...`
          : `agent: ${data.tool.name} ${data.tool.ok ? "done" : "failed"}`,
      );
      browserStatusBox?.classList.toggle("is-agent", active);
      if (browserStop) browserStop.hidden = !active;
      document
        .querySelector('.panel-tab[data-panel="browser"]')
        ?.classList.toggle("is-agent", active);
    }
    const entry = state.entries[data.idx];
    if (!entry) return;
    entry.tools = entry.tools || [];
    let at = entry.tools.findIndex((t) => t.id === data.tool.id);
    if (at >= 0) {
      entry.tools[at] = data.tool;
    } else {
      let found = false;
      for (const round of entry.rounds || []) {
        round.tools = round.tools || [];
        const ri = round.tools.findIndex((t) => t.id === data.tool.id);
        if (ri >= 0) {
          round.tools[ri] = data.tool;
          found = true;
          break;
        }
      }
      if (!found) entry.tools.push(data.tool);
    }
    if (!data.tool.running && /create_file|apply_patch|write|edit/.test(data.tool.name)) {
      const changed = window.__ps.toolFilePath?.(data.tool) || "";
      if (changed) window.__ps.codeRefreshAfterWrite?.(changed);
      else state.workspaceLoaded = false;
    }
    eachBubble(data.idx, (el) => el.replaceWith(bubbleEl(entry, data.idx)));
    scrollBottom(false);
  }

  function appendThought(el, reasoning, label, current = false) {
    if (!reasoning) return;
    const chip = document.createElement("button");
    chip.className = "thought";
    const caret = document.createElement("span");
    caret.className = "caret";
    caret.textContent = ">";
    chip.append(caret, document.createTextNode(` ${label || "Thinking..."}`));

    const box = document.createElement("div");
    box.className = "reasoning";
    box.textContent = reasoning;
    box.hidden = true;
    if (current) box.dataset.current = "1";

    chip.addEventListener("click", () => {
      box.hidden = !box.hidden;
      caret.textContent = box.hidden ? ">" : "v";
    });
    el.append(chip, box);
  }

  function bubbleEl(entry, idx) {
    const el = document.createElement("div");
    el.className = "bubble";
    el.dataset.role = entry.role;
    el.dataset.idx = String(idx);

    const role = document.createElement("div");
    role.className = "role";
    role.textContent = roleLabel(entry.role);
    el.append(role);

    if (entry.working) {
      const working = document.createElement("div");
      working.className = "working-line";
      working.textContent = "waiting for the model...";
      el.append(working);
    }

    // Completed rounds: every thought stays, followed by the tools it produced.
    for (const round of entry.rounds || []) {
      appendThought(el, round.reasoning, round.thought || "Thought");
      if (round.text) {
        const body = document.createElement("div");
        body.className = "body";
        renderBody(body, round.text);
        el.append(body);
      }
      if (round.tools && round.tools.length) {
        const tools = document.createElement("div");
        tools.className = "tools";
        renderTools(tools, round.tools);
        el.append(tools);
      }
    }

    // The current (or final) round.
    appendThought(el, entry.reasoning, entry.thought, true);

    if (entry.image) {
      const img = document.createElement("img");
      img.className = "bubble-img";
      img.alt = "";
      img.src = `data:${entry.image.mime};base64,${entry.image.data}`;
      el.append(img);
    }

    if (entry.text) {
      const body = document.createElement("div");
      body.className = "body";
      renderBody(body, entry.text);
      el.append(body);
    }

    if (entry.tools && entry.tools.length) {
      const tools = document.createElement("div");
      tools.className = "tools";
      renderTools(tools, entry.tools);
      el.append(tools);
    }

    if (entry.stats) {
      const stats = document.createElement("div");
      stats.className = "stats";
      stats.textContent = entry.stats;
      el.append(stats);
    }

    if (entry.role === "assistant" && entry.text) {
      const foot = document.createElement("div");
      foot.className = "bubble-foot";
      const copy = document.createElement("button");
      copy.className = "copy";
      copy.type = "button";
      copy.textContent = "copy";
      copy.title = "Copy this answer";
      copy.setAttribute("aria-label", "Copy answer");
      copy.addEventListener("click", () => {
        navigator.clipboard
          .writeText(entry.text)
          .then(() => showToast("answer copied", "ok", 1200))
          .catch(showError);
      });
      foot.append(copy);
      el.append(foot);
    }

    if (entry.stopped) {
      const stopped = document.createElement("div");
      stopped.className = "stopped-tag";
      stopped.textContent = entry.text
        ? "stopped, partial answer kept"
        : "stopped before any output";
      el.append(stopped);
    }

    return el;
  }

  function nearBottom() {
    return transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 80;
  }

  function scrollBottom(force) {
    if (force || nearBottom()) transcript.scrollTop = transcript.scrollHeight;
  }

  function normalizedLine(line) {
    return String(line || "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "");
  }

  function repetitionDetected(text) {
    if (state.repeatTripped) return true;
    state.repeatBuffer = (state.repeatBuffer + String(text || "")).slice(-24_000);
    if (state.repeatBuffer.length < 300) return false;
    const counts = new Map();
    const lines = state.repeatBuffer.split(/\r?\n/).slice(-80);
    for (const line of lines) {
      const norm = normalizedLine(line);
      if (norm.length < 40) continue;
      const n = (counts.get(norm) || 0) + 1;
      counts.set(norm, n);
      if (n >= 4) return true;
    }
    const probe = state.repeatBuffer.slice(-180).trim();
    if (probe.length >= 120) {
      let occurrences = 0;
      let at = state.repeatBuffer.indexOf(probe);
      while (at !== -1 && occurrences < 4) {
        occurrences += 1;
        at = state.repeatBuffer.indexOf(probe, at + 1);
      }
      if (occurrences >= 3) return true;
    }
    return false;
  }

  function stopForRepetition() {
    if (state.repeatTripped) return;
    state.repeatTripped = true;
    state.stopping = true;
    paintClock();
    setStatus("repetition detected", "stopping the duplicate answer; partial text is kept");
    showToast("repetition detected — stopped the loop", "error", 6000);
    ipc("stop").catch(showError);
  }

  function renderTranscript(entries) {
    state.entries = entries || [];
    transcript.replaceChildren();

    if (!state.entries.length) {
      transcript.hidden = true;
      stage.hidden = false;
      fitCat();
    } else {
      stage.hidden = true;
      transcript.hidden = false;
      state.entries.forEach((entry, i) => transcript.append(bubbleEl(entry, i)));
      scrollBottom(true);
    }
    renderTeamChat();
  }

  function transcriptRoots() {
    return [transcript, teamChatEl].filter(Boolean);
  }

  function findBubble(root, idx) {
    return root ? root.querySelector(`.bubble[data-idx="${idx}"]`) : null;
  }

  function eachBubble(idx, fn) {
    for (const root of transcriptRoots()) {
      const el = findBubble(root, idx);
      if (el) fn(el, root);
    }
  }

  function scrollRoot(root, force) {
    if (!root) return;
    if (force || root.scrollHeight - root.scrollTop - root.clientHeight < 80) {
      root.scrollTop = root.scrollHeight;
    }
  }

  function setGenerating(on) {
    if (on && !state.generating) {
      turnStart = Date.now();
      state.firstToken = false;
      state.stopping = false;
      state.repeatBuffer = "";
      state.repeatTripped = false;
      window.clearInterval(turnTimer);
      turnTimer = window.setInterval(paintClock, 1000);
    } else if (!on && state.generating) {
      window.clearInterval(turnTimer);
      turnTimer = 0;
    }
    state.generating = on;
    const clock = $("#turn-clock");
    if (clock) clock.hidden = !on;
    if (on) paintClock();
    refreshSend();
    renderTeamChrome();
  }

  let turnStart = 0;
  let turnTimer = 0;

  function paintClock() {
    const clock = $("#turn-clock");
    if (!clock) return;
    if (!state.generating) {
      clock.hidden = true;
      return;
    }
    const seconds = Math.floor((Date.now() - turnStart) / 1000);
    clock.textContent = state.stopping
      ? "stopping..."
      : `${state.firstToken ? "" : "waiting "}${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
    clock.classList.toggle("is-long", seconds >= 60 || state.stopping);
  }

  // --------------------------------------------------------------- session / status
  function setSession(s) {
    if (!s) return;
    const tokens = $("#st-tokens");
    const context = $("#st-context");
    const speed = $("#st-speed");
    if (tokens) tokens.textContent = `${s.in} / ${s.out} out`;
    if (context) context.textContent = `${s.ctx} / ${s.max}`;
    if (speed) speed.textContent = `${s.speed} tok/s`;
    if (typeof s.team === "boolean") {
      const entering = s.team && !state.teamChat;
      state.teamChat = s.team;
      if (!s.team) {
        state.team = [];
        teamMemberId = "";
        teamSignature = "";
      }
      if (state.teamChat) renderTeamChat();
      else if (teamChatEl) teamChatEl.replaceChildren();
      renderTeam();
      renderTeamBoard();
      renderTeamChrome();
      if (state.teamChat) refreshTeam();
      if (entering) activate("team");
    }
  }

  function setMeter(m) {
    if (!m) return;
    const fill = Math.max(0, Math.min(1, Number(m.fill) || 0));
    const bar = $("#meter-fill");
    bar.style.width = `${fill * 100}%`;
    bar.style.background =
      fill >= 0.9 ? "var(--red)" : fill >= 0.7 ? "var(--amber)" : "var(--accent)";
    const label = $("#meter-label");
    label.textContent = m.label || "";
    label.style.color = fill >= 0.9 ? "var(--red)" : fill >= 0.7 ? "var(--amber)" : "var(--muted)";
    $("#compaction").hidden = fill < 0.7;
  }

  function setStatus(text, detail) {
    if (text !== undefined) $("#status").textContent = text;
    if (detail !== undefined) {
      $("#detail").textContent = detail;
      $("#detail").title = detail;
    }
  }

  function fmtCompactDuration(ms) {
    const total = Math.round((Number(ms) || 0) / 1000);
    if (total < 60) return `${total}s`;
    return `${Math.floor(total / 60)}m ${total % 60}s`;
  }

  function setLastCompaction(c) {
    const el = $("#last-compact");
    if (!el) return;
    if (!c) {
      el.hidden = true;
      el.textContent = "";
      el.title = "";
      el.classList.remove("warn");
      return;
    }
    el.hidden = false;
    el.classList.toggle("warn", c.status === "failed");
    if (c.status === "failed") {
      el.textContent = "last compact: failed";
    } else if (c.status === "nothing to compact") {
      el.textContent = "last compact: no change";
    } else {
      el.textContent = `last compact: ${c.before}→${c.after} · ${fmtCompactDuration(c.duration_ms)}`;
    }
    el.title = [c.detail, c.summary].filter(Boolean).join("\n\n").slice(0, 2000);
  }

  function onCompactionAudit(d) {
    if (!d) return;
    setLastCompaction(d);
  }

  let compactStarted = 0;
  let compactTimer = 0;

  function paintCompact() {
    const elapsed = $("#compact-elapsed");
    if (!elapsed || !state.compacting) return;
    const seconds = Math.floor((Date.now() - compactStarted) / 1000);
    elapsed.textContent = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }

  function setCompaction(active, detail) {
    const was = state.compacting;
    state.compacting = !!active;
    const banner = $("#compact-banner");
    const composer = $("#composer");
    if (composer) composer.classList.toggle("has-compacting", state.compacting);
    if (!banner) return;
    if (active) {
      if (!was) compactStarted = Date.now();
      banner.hidden = false;
      $("#compact-label").textContent = "Compacting context...";
      $("#compact-detail").textContent = detail || "";
      paintCompact();
      if (!compactTimer) compactTimer = setInterval(paintCompact, 1000);
    } else {
      banner.hidden = true;
      $("#compact-detail").textContent = "";
      if (compactTimer) {
        clearInterval(compactTimer);
        compactTimer = 0;
      }
    }
    refreshSend();
  }

  function fmtTokens(n) {
    const value = Number(n) || 0;
    if (value >= 1000) return `${(value / 1000).toFixed(1)}k`;
    return String(value);
  }

  function openContext() {
    ipc("context")
      .then(renderContext)
      .catch(showError);
  }

  function renderContext(c) {
    if (!c) return;
    suppressBrowser();
    state.context = c;
    const panel = $("#context-panel");
    const body = $("#context-body");
    body.replaceChildren();
    panel.hidden = false;

    const total = document.createElement("div");
    total.className = "ctx-total";
    const used = document.createElement("b");
    used.textContent = fmtTokens(c.prompt);
    const limit = document.createElement("span");
    limit.textContent = `/ ${fmtTokens(c.limit)}  (${Math.round(Number(c.pct) || 0)}%)`;
    const completion = document.createElement("span");
    completion.textContent = `last out ${fmtTokens(c.completion)}`;
    total.append(used, limit, completion);
    body.append(total);

    const bar = document.createElement("div");
    bar.className = "ctx-bar";
    const fill = document.createElement("i");
    fill.style.width = `${Math.max(0, Math.min(100, Number(c.pct) || 0))}%`;
    bar.append(fill);
    body.append(bar);

    const model = document.createElement("div");
    model.className = "ctx-note";
    model.textContent = `${c.model || "no model"} · ${c.code ? "code mode" : "chat"}${c.workspace ? ` · ${c.workspace}` : ""}`;
    body.append(model);

    const cap = Math.max(1, Number(c.limit) || 1);
    for (const section of c.sections || []) {
      const row = document.createElement("div");
      row.className = "ctx-section";
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = section.name;
      const track = document.createElement("div");
      track.className = "track";
      const seg = document.createElement("i");
      seg.style.width = `${Math.min(100, (Number(section.tokens) || 0) / cap * 100)}%`;
      track.append(seg);
      const num = document.createElement("span");
      num.className = "num";
      num.textContent = fmtTokens(section.tokens);
      row.append(name, track, num);
      body.append(row);
    }

    if (c.files && c.files.length) {
      const title = document.createElement("div");
      title.className = "ctx-note";
      title.textContent = "files pinned with @";
      const files = document.createElement("div");
      files.className = "ctx-files";
      for (const file of c.files) {
        const row = document.createElement("div");
        row.className = "ctx-file";
        const path = document.createElement("span");
        path.className = "path";
        path.textContent = file.path;
        path.title = `${file.hash} · ${file.lines} lines`;
        const meta = document.createElement("span");
        meta.className = "meta";
        meta.textContent = `${fmtTokens(file.tokens)} tok${file.truncated ? " · truncated" : ""}`;
        row.append(path, meta);
        files.append(row);
      }
      body.append(title, files);
    }

    const note = document.createElement("p");
    note.className = "ctx-note";
    note.textContent = c.prompt
      ? "Total is the server's prompt usage; the split is an estimate. Tool schemas and chat-template overhead are included in template/other."
      : "No request yet. Start the server and send a message to see the real prompt budget.";
    body.append(note);
  }

  function closeContext() {
    $("#context-panel").hidden = true;
    restoreBrowser();
  }

  $("#context-open").addEventListener("click", openContext);
  $("#context-close").addEventListener("click", closeContext);
  $("#context-panel").addEventListener("mousedown", (event) => {
    if (event.target === $("#context-panel")) closeContext();
  });

  let approvalId = 0;

  function onApproval(d) {
    if (!d) return;
    suppressBrowser();
    approvalId = Number(d.id) || 0;
    $("#approval-title").textContent = d.title || "Approval";
    $("#approval-body").textContent = d.body || "";
    $("#approval-panel").hidden = false;
    setStatus("approval required", d.title || "");
    window.focus();
    $("#approval-apply").focus();
  }

  function onApprovalClosed() {
    approvalId = 0;
    $("#approval-panel").hidden = true;
    restoreBrowser();
  }

  function onCompaction(d) {
    if (!d) return;
    setCompaction(!!d.active, d.detail || "");
  }

  function onCompacted(d) {
    if (!d) return;
    setCompaction(false);
    if (d.entries) renderTranscript(d.entries);
    if (d.chat_id) state.chatId = d.chat_id;
    if (d.chats) setChats(d.chats);
    setSession(d.session);
    setMeter(d.meter);
    setLastCompaction(d.last_compaction);
    setStatus(d.status, d.detail);
    scrollBottom(true);
  }

  addEventListener("keydown", (event) => {
    if ($("#approval-panel").hidden) return;
    if (event.key === "Enter") {
      event.preventDefault();
      answerApproval(true);
    } else if (event.key === "Escape") {
      event.preventDefault();
      answerApproval(false);
    }
  });

  function answerApproval(ok, session = false) {
    const id = approvalId;
    approvalId = 0;
    $("#approval-panel").hidden = true;
    flashComposerHint(ok ? (session ? "approval: session grant" : "approval: allow once") : "approval: denied");
    if (id) ipc("approval", { id, ok, session }).catch(showError);
  }

  $("#approval-apply").addEventListener("click", () => answerApproval(true));
  $("#approval-session").addEventListener("click", () => answerApproval(true, true));
  $("#approval-cancel").addEventListener("click", () => answerApproval(false));
  window.__psApprove = (ok, session = false) => answerApproval(!!ok, !!session);

  function onServer(s) {
    if (!s) return;
    state.ready = !!s.ready;
    state.vision = s.vision !== false;
    if (s.model && s.model !== state.modelName) {
      state.modelName = s.model;
      const name = $("#model-name");
      if (name) {
        name.textContent = s.model;
        name.title = s.model;
      }
    }
    if (typeof s.compacting === "boolean") {
      if (s.compacting) setCompaction(true, s.detail || "");
      else if (state.compacting) setCompaction(false);
    }
    setStatus(s.status, s.detail);
    $("#detail").title = s.detail || "";
    $("#settings-server").textContent = `Server: ${s.detail || "no server"}`;
    $("#settings-server").style.color = s.low_vram ? "var(--amber)" : "var(--muted)";
    $("#server-state").textContent = s.ready
      ? [
          s.engine,
          s.model,
          `ctx ${s.ctx_max}`,
          s.slots ? `${s.slots} slot${s.slots === 1 ? "" : "s"}` : "",
          s.origin,
          s.vram,
        ]
          .filter(Boolean)
          .join("  ·  ")
      : "server not running";
    updateHint();
  }

  // --------------------------------------------------------------- panels
  function setProjects(projects, current) {
    state.projects = projects || [];
    state.project = current || "";
    const active = state.projects.find((project) => project.id === state.project);
    const name = $("#project-current-name");
    const path = $("#project-current-path");
    const badge = $("#project-current-badge");
    if (name) name.textContent = active ? active.name : "no project";
    if (path) {
      path.textContent = active ? active.path : "open a folder to start";
      path.title = active ? active.path : "";
    }
    if (badge) {
      badge.textContent = active
        ? active.parent
          ? "workspace"
          : active.default
            ? "default"
            : active.pinned
              ? "pinned"
              : ""
        : "";
    }
    const branch = $("#project-current-branch");
    if (branch) {
      branch.hidden = !active || !active.branch;
      branch.textContent = active && active.branch ? `branch: ${active.branch}` : "";
    }
    const newChatButton = $("#project-new-chat");
    if (newChatButton) newChatButton.disabled = !active;
    const newWorkspaceButton = $("#new-workspace");
    if (newWorkspaceButton) newWorkspaceButton.disabled = !active || !!active.parent;
    const defaultButton = $("#project-default");
    if (defaultButton) {
      defaultButton.disabled = !active;
      defaultButton.hidden = !active || active.default;
      defaultButton.textContent = "default";
    }
    const pinButton = $("#project-pin");
    if (pinButton) {
      pinButton.disabled = !active;
      pinButton.hidden = !active || !!active.parent;
      pinButton.textContent = active && active.pinned ? "unpin" : "pin";
    }
    const mergeButton = $("#project-merge");
    if (mergeButton) {
      mergeButton.disabled = !active || !active.parent;
      mergeButton.hidden = !active || !active.parent;
    }
    const removeButton = $("#project-remove");
    if (removeButton) {
      removeButton.disabled = !active;
      removeButton.hidden = !active || active.default;
      removeButton.title = active && active.parent
        ? "Delete this workspace worktree"
        : "Remove from the list; the folder is kept";
      removeButton.textContent = active && active.parent ? "delete" : "remove";
    }
    const addProjectButton = (box, project, child = false) => {
      const button = document.createElement("button");
      button.className = "ghost" + (child ? " project-child" : "");
      const prefix = child ? "↳ " : "";
      const suffix = project.default ? " *" : project.pinned ? " ^" : "";
      button.textContent = prefix + project.name + suffix;
      button.title =
        project.path +
        (project.parent
          ? `\nworkspace · ${project.branch || "worktree"}`
          : project.default
            ? "\ndefault project"
            : project.pinned
              ? "\npinned"
              : "");
      button.addEventListener("click", () => openProject(project.id));
      box.append(button);
    };

    const activeChildren = state.projects.filter(
      (project) => project.id !== state.project && project.parent === state.project
    );
    const workspacesTitle = $("#workspaces-title");
    const workspacesBox = $("#workspaces");
    if (workspacesTitle) workspacesTitle.hidden = !activeChildren.length;
    if (workspacesBox) {
      workspacesBox.hidden = !activeChildren.length;
      workspacesBox.replaceChildren();
      for (const child of activeChildren) addProjectButton(workspacesBox, child, true);
    }

    const top = state.projects.filter(
      (project) => project.id !== state.project && !project.parent
    );
    const known = new Set(state.projects.map((project) => project.id));
    const orphaned = state.projects.filter(
      (project) =>
        project.id !== state.project && project.parent && !known.has(project.parent)
    );
    const title = $("#projects-title");
    if (title) title.hidden = !top.length && !orphaned.length;
    const box = $("#projects");
    box.replaceChildren();
    box.hidden = !top.length && !orphaned.length;
    for (const project of top) {
      addProjectButton(box, project);
      for (const child of state.projects) {
        if (child.id !== state.project && child.parent === project.id) {
          addProjectButton(box, child, true);
        }
      }
    }
    for (const project of orphaned) addProjectButton(box, project);
  }

  function applyProject(d) {
    if (!d) return;
    state.project = d.project || "";
    state.projectName = d.project_name || "";
    state.workspace = d.workspace || "";
    state.settings.workspace = state.workspace;
    state.chatId = d.chat_id || "";
    setProjects(d.projects, state.project);
    setChats(d.chats);
    renderTranscript(d.entries || []);
    setSession(d.session);
    setMeter(d.meter);
    setLastCompaction(d.last_compaction);
    onServer(d.server);
    const path = $("#project-path");
    if (path) path.value = state.workspace;
    if (d.permissions) {
      state.mcp = d.permissions.mcp === "allow";
      $("#mcp").classList.toggle("is-on", state.mcp);
      $("#mcp").title = state.mcp
        ? "MCP enabled by this project; click to refresh the server count"
        : "offer the configured MCP servers' tools in this session";
    }
    $("#code").classList.toggle("is-on", state.code);
    state.workspaceLoaded = false;
    window.__ps.codeWorkspaceReset?.();
    if (state.code) loadWorkspaceFiles();
    updateHint();
    closeContext();
  }

  function openProject(id) {
    ipc("open_project", { id })
      .then(applyProject)
      .catch(showError);
  }

  function pickProject() {
    ipc("pick_project")
      .then((d) => {
        if (d && !d.cancelled) applyProject(d);
      })
      .catch(showError);
  }

  function setChats(chats) {
    state.chats = chats || [];
    const box = $("#chats");
    box.replaceChildren();

    if (!state.chats.length) {
      const empty = document.createElement("div");
      empty.className = "empty";
      empty.textContent = "no saved chats yet";
      box.append(empty);
      return;
    }

    for (const c of state.chats) {
      const row = document.createElement("div");
      row.className = "chat-row";

      const b = document.createElement("button");
      b.className = "ghost";
      if (c.id === state.chatId) b.classList.add("is-active");
      if (c.team) b.classList.add("is-team");
      b.textContent = c.team ? `team · ${c.title}` : c.title;
      b.title = c.title;
      b.addEventListener("click", () => openChat(c.id));

      const pop = document.createElement("button");
      pop.className = "ghost chat-window";
      pop.textContent = "↗";
      pop.title = "Open this chat in a separate window";
      pop.setAttribute("aria-label", `Open ${c.title} in a separate window`);
      pop.addEventListener("click", (event) => {
        event.stopPropagation();
        ipc("open_chat_window", { id: c.id })
          .then((d) => setStatus(d.status, d.detail || ""))
          .catch(showError);
      });

      const split = document.createElement("button");
      split.className = "ghost chat-window chat-split";
      split.textContent = "◫";
      split.title = "Split this chat beside the main window";
      split.setAttribute("aria-label", `Split ${c.title} beside the main window`);
      split.addEventListener("click", (event) => {
        event.stopPropagation();
        ipc("open_chat_window", { id: c.id, tile: true })
          .then((d) => setStatus(d.status, d.detail || ""))
          .catch(showError);
      });

      const move = document.createElement("button");
      move.className = "ghost chat-window chat-move";
      move.textContent = "⇄";
      move.title = "Move this chat to another project";
      move.setAttribute("aria-label", `Move ${c.title} to another project`);
      move.addEventListener("click", (event) => {
        event.stopPropagation();
        openMoveChat(c);
      });

      row.append(b);
      if (!c.team) row.append(pop, split);
      row.append(move);
      box.append(row);
    }
  }

  function openMoveChat(chat) {
    state.moveChat = chat || null;
    const modal = $("#move-chat");
    const list = $("#move-list");
    const label = $("#move-chat-label");
    if (!modal || !list || !label || !chat) return;
    label.textContent = `Move “${chat.title}” to another project:`;
    list.replaceChildren();
    const targets = state.projects.filter((project) => project.id !== state.project);
    if (!targets.length) {
      const empty = document.createElement("div");
      empty.className = "move-empty";
      empty.textContent = "Open another project first.";
      list.append(empty);
    } else {
      for (const project of targets) {
        const button = document.createElement("button");
        button.className = "move-project";
        const name = document.createElement("span");
        name.className = "move-project-name";
        name.textContent = project.name + (project.default ? "  ·  default" : "");
        const path = document.createElement("span");
        path.className = "move-project-path";
        path.textContent = project.path;
        button.append(name, path);
        button.addEventListener("click", () => moveChatTo(project.id));
        list.append(button);
      }
    }
    modal.hidden = false;
  }

  function closeMoveChat() {
    const modal = $("#move-chat");
    if (modal) modal.hidden = true;
    state.moveChat = null;
  }

  function moveChatTo(project) {
    if (!state.moveChat) return;
    const id = state.moveChat.id;
    ipc("move_chat", { id, project })
      .then((d) => {
        closeMoveChat();
        applyProject(d);
        activate(state.teamChat ? "team" : "chat");
        setStatus("chat moved", "the transcript and sidecars moved with it");
      })
      .catch(showError);
  }

  function openWorkspaceModal() {
    const active = state.projects.find((project) => project.id === state.project);
    if (!active || active.parent) return;
    const modal = $("#workspace-modal");
    const name = $("#workspace-name");
    const label = $("#workspace-label");
    if (!modal || !name || !label) return;
    label.textContent = `Create a Git worktree from ${active.name}. It gets its own branch, folder and chats.`;
    name.value = "";
    modal.hidden = false;
    name.focus();
  }

  function closeWorkspaceModal() {
    const modal = $("#workspace-modal");
    if (modal) modal.hidden = true;
  }

  function createWorkspace() {
    const name = $("#workspace-name")?.value.trim() || "";
    if (!name) {
      $("#workspace-name")?.focus();
      return;
    }
    ipc("new_workspace", { name })
      .then((d) => {
        closeWorkspaceModal();
        applyProject(d);
        activate("chat");
        setStatus("workspace created", "a new Git worktree is ready");
      })
      .catch(showError);
  }

  function setModels(models) {
    state.models = models || [];
    renderModels();
  }

  function renderModels() {
    const box = $("#models-list");
    box.replaceChildren();

    if (!state.models.length) {
      const empty = document.createElement("div");
      empty.className = "empty";
      empty.textContent = "No GGUF files found under your models folder.";
      box.append(empty);
      return;
    }

    for (const m of state.models) {
      const b = document.createElement("button");
      b.className = "model";
      if (m.path === state.selModel) b.classList.add("is-selected");

      const text = document.createElement("span");
      text.className = "model-text";
      const title = document.createElement("span");
      title.className = "model-title";
      title.textContent = m.title;
      const meta = document.createElement("span");
      meta.className = "model-meta";
      meta.textContent = m.meta;
      text.append(title, meta);

      const selected = document.createElement("span");
      selected.className = "selected";
      selected.textContent = m.path === state.selModel ? "SELECTED" : "";

      b.append(text, selected);
      b.addEventListener("click", () => pickModel(m.path));
      box.append(b);
    }
  }

  function fmtBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(2)} GiB`;
    if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} MiB`;
    if (n >= 1024) return `${(n / 1024).toFixed(0)} KiB`;
    return `${n} B`;
  }

  function hfText(value) {
    if (value === null || value === undefined) return "";
    if (Array.isArray(value)) return value.map(hfText).filter(Boolean).join(", ");
    if (typeof value === "object") return JSON.stringify(value);
    return String(value);
  }

  function hfDate(value) {
    if (!value) return "";
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? String(value) : date.toLocaleDateString();
  }

  function hfStatus(text, error = false) {
    const el = $("#hf-status");
    if (!el) return;
    el.textContent = text || "";
    el.style.color = error ? "var(--red)" : "";
  }

  function renderHfHits() {
    const box = $("#hf-results");
    if (!box) return;
    box.replaceChildren();
    box.hidden = !state.hfHits.length;
    for (const hit of state.hfHits) {
      const button = document.createElement("button");
      button.className = "hf-hit";
      if (hit.id === state.hfRepo) button.classList.add("is-active");
      const id = document.createElement("span");
      id.className = "hf-hit-id";
      id.textContent = hit.id;
      const meta = document.createElement("span");
      meta.className = "hf-hit-meta";
      meta.textContent = [
        `${Number(hit.downloads || 0).toLocaleString()} downloads`,
        `${Number(hit.likes || 0).toLocaleString()} likes`,
        hfDate(hit.last_modified),
      ]
        .filter(Boolean)
        .join("  ·  ");
      button.append(id, meta);
      button.addEventListener("click", () => selectHfRepo(hit));
      box.append(button);
    }
  }

  function renderHfCard() {
    const box = $("#hf-card");
    if (!box) return;
    const info = state.hfInfo;
    if (!info) {
      box.hidden = true;
      box.replaceChildren();
      return;
    }
    box.hidden = false;
    box.replaceChildren();

    let image = null;
    if (info.avatar_url) {
      image = document.createElement("img");
      image.className = "hf-avatar";
      image.alt = `${info.author || info.id} emblem`;
      image.src = info.avatar_url;
      image.referrerPolicy = "no-referrer";
      image.addEventListener("error", () => {
        image.replaceWith(hfMonogram(info.author || info.id));
      });
    } else {
      image = hfMonogram(info.author || info.id);
    }

    const main = document.createElement("div");
    main.className = "hf-card-main";
    const title = document.createElement("div");
    title.className = "hf-card-title";
    title.textContent = (info.id || "").split("/").pop() || info.id || "model";
    const id = document.createElement("div");
    id.className = "hf-card-id";
    id.textContent = info.id || "";
    const stats = document.createElement("div");
    stats.className = "hf-card-stats";
    stats.textContent = [
      `${Number(info.downloads || 0).toLocaleString()} downloads`,
      `${Number(info.likes || 0).toLocaleString()} likes`,
      info.pipeline_tag,
      info.library_name,
      hfDate(info.last_modified) ? `updated ${hfDate(info.last_modified)}` : "",
    ]
      .filter(Boolean)
      .join("  ·  ");

    const card = info.card && typeof info.card === "object" ? info.card : {};
    const badges = [];
    for (const [label, value] of [
      ["license", card.license],
      ["gated", info.gated === true ? "yes" : info.gated === "auto" || info.gated === "manual" ? info.gated : ""],
      ["base", card.base_model],
      ["languages", card.language],
      ["quantized by", card.quantized_by],
    ]) {
      const text = hfText(value);
      if (text) badges.push(`${label}: ${text}`);
    }
    for (const tag of (info.tags || []).filter((tag) => !tag.startsWith("base_model:")).slice(0, 8)) {
      badges.push(tag);
    }
    const badgeBox = document.createElement("div");
    badgeBox.className = "hf-card-badges";
    for (const badge of badges) {
      const span = document.createElement("span");
      span.className = "hf-badge";
      span.textContent = badge;
      badgeBox.append(span);
    }

    const meta = document.createElement("div");
    meta.className = "hf-card-meta";
    const bits = [];
    if (hfText(card.model_name)) bits.push(`name: ${hfText(card.model_name)}`);
    if (hfText(card.model_type)) bits.push(`type: ${hfText(card.model_type)}`);
    if (hfText(card.datasets)) bits.push(`datasets: ${hfText(card.datasets)}`);
    if (hfText(card.metrics)) bits.push(`metrics: ${hfText(card.metrics)}`);
    meta.textContent = bits.join("  ·  ");

    main.append(title, id, stats, badgeBox, meta);
    const images = (info.images || []).slice(0, 4);
    if (images.length) {
      const gallery = document.createElement("div");
      gallery.className = "hf-gallery";
      for (const url of images) {
        const img = document.createElement("img");
        img.className = "hf-card-image";
        img.loading = "lazy";
        img.referrerPolicy = "no-referrer";
        img.alt = "";
        img.src = url;
        img.addEventListener("error", () => img.remove());
        gallery.append(img);
      }
      main.append(gallery);
    }
    if (info.readme) {
      const details = document.createElement("details");
      details.className = "hf-readme";
      const summary = document.createElement("summary");
      summary.textContent = "model card";
      const body = document.createElement("div");
      body.className = "hf-readme-body";
      body.append(hfMarkdown(info.readme));
      details.append(summary, body);
      main.append(details);
    }
    box.append(image, main);
  }

  function hfInline(target, text) {
    const parts = String(text).split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
    for (const part of parts) {
      if (!part) continue;
      if (part.startsWith("**") && part.endsWith("**")) {
        const bold = document.createElement("strong");
        bold.textContent = part.slice(2, -2);
        target.append(bold);
      } else if (part.startsWith("`") && part.endsWith("`")) {
        const code = document.createElement("code");
        code.textContent = part.slice(1, -1);
        target.append(code);
      } else {
        target.append(document.createTextNode(part));
      }
    }
  }

  function hfMarkdown(text) {
    const frag = document.createDocumentFragment();
    const lines = String(text || "").split(/\r?\n/);
    let code = null;
    let list = null;
    let para = null;
    const flushPara = () => {
      para = null;
    };
    const flushCode = () => {
      if (!code) return;
      const pre = document.createElement("pre");
      pre.textContent = code.join("\n");
      frag.append(pre);
      code = null;
    };
    for (const line of lines) {
      if (line.trim().startsWith("```")) {
        flushPara();
        list = null;
        if (code) flushCode();
        else {
          flushCode();
          code = [];
        }
        continue;
      }
      if (code) {
        code.push(line);
        continue;
      }
      if (!line.trim()) {
        flushPara();
        list = null;
        continue;
      }
      if (/^!\[/.test(line.trim())) continue;
      const heading = /^(#{1,6})\s+(.*)$/.exec(line);
      if (heading) {
        flushPara();
        list = null;
        const h = document.createElement("div");
        h.className = `hf-md-h${heading[1].length}`;
        h.textContent = heading[2];
        frag.append(h);
        continue;
      }
      const item = /^\s*(?:[-*+]|\d+[.)])\s+(.*)$/.exec(line);
      if (item) {
        flushPara();
        if (!list) {
          list = document.createElement("ul");
          frag.append(list);
        }
        const li = document.createElement("li");
        hfInline(li, item[1].replace(/\[([^\]]+)\]\([^)]+\)/g, "$1"));
        list.append(li);
        continue;
      }
      list = null;
      if (!para) {
        para = document.createElement("p");
        frag.append(para);
      } else {
        para.append(" ");
      }
      hfInline(para, line.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1"));
    }
    flushPara();
    flushCode();
    return frag;
  }

  function hfMonogram(name) {
    const box = document.createElement("div");
    box.className = "hf-monogram";
    box.textContent = (String(name || "?").trim()[0] || "?").toUpperCase();
    return box;
  }

  function splitGroups(files) {
    const groups = new Map();
    for (const file of files) {
      const match = file.path.match(/^(.*)-(\d{4,5})-of-(\d{4,5})\.gguf$/i);
      if (!match) continue;
      const key = match[1];
      if (!groups.has(key)) groups.set(key, { key, count: Number(match[3]), files: [] });
      groups.get(key).files.push(file);
    }
    return [...groups.values()].filter((group) => group.count > 1);
  }

  function renderHfFiles() {
    const box = $("#hf-files");
    if (!box) return;
    box.replaceChildren();
    if (!state.hfRepo || !state.hfFiles.length) {
      box.hidden = true;
      return;
    }
    box.hidden = false;
    const groups = splitGroups(state.hfFiles);
    const grouped = new Set(groups.flatMap((group) => group.files.map((file) => file.path)));
    const rows = [];
    for (const group of groups) {
      rows.push({
        label: `${group.key}.gguf`,
        meta: `${group.count} shards · ${fmtBytes(group.files.reduce((sum, file) => sum + Number(file.size || 0), 0))}`,
        files: group.files,
      });
    }
    for (const file of state.hfFiles) {
      if (grouped.has(file.path)) continue;
      rows.push({ label: file.path, meta: fmtBytes(file.size), files: [file] });
    }
    for (const row of rows) {
      const line = document.createElement("div");
      line.className = "hf-file";
      const path = document.createElement("span");
      path.className = "hf-file-path";
      path.textContent = row.label;
      path.title = row.label;
      const size = document.createElement("span");
      size.className = "hf-file-size";
      size.textContent = row.meta;
      const button = document.createElement("button");
      button.className = "ghost";
      button.textContent = row.files.length > 1 ? "download set" : "download";
      button.disabled = state.hfDownloading;
      button.addEventListener("click", () => startHfDownload(row.files));
      line.append(path, size, button);
      box.append(line);
    }
  }

  function selectHfRepo(hit) {
    state.hfRepo = hit.id;
    state.hfInfo = null;
    state.hfFiles = [];
    renderHfHits();
    renderHfCard();
    renderHfFiles();
    hfStatus(`loading ${hit.id} model card...`);
    ipc("hf_info", { repo: hit.id }).catch((e) => hfStatus(e.message, true));
    ipc("hf_files", { repo: hit.id, rev: "main" }).catch((e) => hfStatus(e.message, true));
  }

  function searchHf() {
    const query = $("#hf-query")?.value.trim() || "";
    if (!query) {
      $("#hf-query")?.focus();
      return;
    }
    state.hfRepo = "";
    state.hfQuery = query;
    state.hfInfo = null;
    state.hfFiles = [];
    state.hfHits = [];
    renderHfHits();
    renderHfCard();
    renderHfFiles();
    hfStatus(`searching for “${query}”...`);
    ipc("hf_search", { query, limit: 30 }).catch((e) => hfStatus(e.message, true));
  }

  function startHfDownload(files) {
    if (!state.hfRepo || state.hfDownloading || !files.length) return;
    state.hfDownloading = true;
    state.hfProgress = null;
    renderHfFiles();
    const box = $("#hf-download");
    if (box) box.hidden = false;
    const label = $("#hf-download-label");
    if (label) label.textContent = `starting ${files.length === 1 ? files[0].path : `${files.length} shards`}`;
    const bar = $("#hf-progress-bar");
    if (bar) bar.style.width = "0%";
    const cancel = $("#hf-cancel");
    if (cancel) cancel.disabled = false;
    ipc("hf_download", {
      repo: state.hfRepo,
      rev: "main",
      files: files.map((file) => ({
        path: file.path,
        size: Number(file.size || 0),
        sha: (file.lfs && file.lfs.oid) || file.sha || "",
      })),
    }).catch((error) => {
      state.hfDownloading = false;
      hfStatus(error.message, true);
      renderHfFiles();
    });
  }

  function onHf(data) {
    if (!data || !data.type) return;
    if (data.type === "search") {
      if (data.query && data.query !== state.hfQuery) return;
      state.hfHits = Array.isArray(data.hits) ? data.hits : [];
      renderHfHits();
      hfStatus(
        state.hfHits.length
          ? `${state.hfHits.length} GGUF repo${state.hfHits.length === 1 ? "" : "s"} for “${data.query}”`
          : `no GGUF repos matched “${data.query}”`
      );
      return;
    }
    if (data.type === "info") {
      if (data.repo !== state.hfRepo) return;
      state.hfInfo = data.info;
      renderHfCard();
      hfStatus(
        state.hfFiles.length
          ? `${state.hfFiles.length} GGUF file${state.hfFiles.length === 1 ? "" : "s"} in ${data.repo}`
          : `model card loaded for ${data.repo}`
      );
      return;
    }
    if (data.type === "files") {
      if (data.repo !== state.hfRepo) return;
      state.hfFiles = Array.isArray(data.files) ? data.files : [];
      renderHfFiles();
      hfStatus(
        state.hfFiles.length
          ? `${state.hfFiles.length} GGUF file${state.hfFiles.length === 1 ? "" : "s"} in ${data.repo}`
          : `no GGUF files in ${data.repo}`
      );
      return;
    }
    if (data.type === "download") {
      state.hfDownloading = true;
      const overall = Number(data.overall_total || 0);
      const done = Number(data.overall_done || 0);
      const pct = overall > 0 ? Math.min(100, (done / overall) * 100) : 0;
      const bar = $("#hf-progress-bar");
      if (bar) bar.style.width = `${pct.toFixed(1)}%`;
      const label = $("#hf-download-label");
      if (label) {
        const parts = [
          data.phase === "start" ? "starting" : `${pct.toFixed(1)}%`,
          data.count > 1 ? `${data.path} (${data.index}/${data.count})` : data.path,
          overall > 0 ? `${fmtBytes(done)} / ${fmtBytes(overall)}` : "",
          data.speed > 0 ? `${fmtBytes(data.speed)}/s` : "",
        ].filter(Boolean);
        label.textContent = parts.join("  ·  ");
      }
      renderHfFiles();
      return;
    }
    if (data.type === "downloaded") {
      state.hfDownloading = false;
      state.hfProgress = null;
      renderHfFiles();
      const box = $("#hf-download");
      if (box) box.hidden = true;
      const count = Array.isArray(data.files) ? data.files.length : 0;
      hfStatus(`downloaded ${count} file${count === 1 ? "" : "s"} (${fmtBytes(data.bytes)})`);
      const first = Array.isArray(data.files) ? data.files[0]?.path : "";
      ipc("refresh_models")
        .then((result) => {
          setModels(result.models);
          const hit = (result.models || []).find((model) => model.path === first);
          if (hit) selectModel(hit.path, false).catch(showError);
          else if (first) selectModel(first, false).catch(showError);
        })
        .catch(showError);
      return;
    }
    if (data.type === "error") {
      state.hfDownloading = false;
      renderHfFiles();
      hfStatus(data.error, true);
      const box = $("#hf-download");
      if (box && data.scope === "download") {
        const label = $("#hf-download-label");
        if (label) label.textContent = data.error;
      }
    }
  }

  function refreshHfStatus() {
    ipc("hf_status")
      .then((data) => {
        state.hfDownloading = !!data.busy;
        renderHfFiles();
      })
      .catch(() => {});
  }

  function setModel(path, name) {
    state.selModel = path || "";
    state.modelName = name || "no model";
    $("#model-name").textContent = state.modelName;
    $("#model-name").title = state.modelName;
    renderModels();
  }

  function applyRea(d) {
    if (!d) return;
    $("#rea-toggle").checked = !!d.enabled;
    const names = d.servers || [];
    $("#rea-status").textContent = d.enabled
      ? `REA enabled. Configured servers: ${names.join(", ") || "none"}. Click mcp in the composer to load it.`
      : d.configured
        ? "REA is configured but disabled."
        : "REA is not configured.";
  }

  function fillSettings(s) {
    state.settings = s || {};
    for (const input of $$("[data-field]")) {
      const key = input.dataset.field;
      if (s && s[key] !== undefined) {
        if (input.type === "checkbox") input.checked = !!s[key];
        else input.value = s[key];
      }
    }
    const teamEdge = $("#team-edge");
    if (teamEdge && s && s.team_edge_plan !== undefined) {
      teamEdge.checked = !!s.team_edge_plan;
    }
  }

  function collectSettings() {
    const out = {
      model: state.selModel,
      web: state.web,
      code: state.code,
      code_think: state.think,
    };
    for (const input of $$("[data-field]")) {
      out[input.dataset.field] =
        input.type === "checkbox" ? input.checked : input.value;
    }
    return out;
  }

  let saveTimer = 0;
  function saveSettingsSoon() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      ipc("save_settings", { settings: collectSettings() })
        .then((d) => {
          state.settings = d.settings;
          if (d.settings && d.settings.code !== undefined) {
            state.code = !!d.settings.code;
            state.think = !!d.settings.code_think;
            state.workspace = d.settings.workspace || "";
            $("#code").classList.toggle("is-on", state.code);
            updateHint();
          }
          if (d.model_name) $("#model-name").textContent = d.model_name;
          showToast("settings saved", "ok", 1200);
        })
        .catch(showError);
    }, 500);
  }

  // --------------------------------------------------------------- pending image
  function setPending(p) {
    state.pending = p;
    const box = $("#pending");
    const composer = $("#composer");
    box.hidden = !p;
    composer.classList.toggle("has-pending", !!p);
    if (p) {
      $("#pending-img").src = `data:${p.mime};base64,${p.b64}`;
      $("#pending-label").textContent = p.label || "image";
    } else {
      $("#pending-img").removeAttribute("src");
      $("#pending-label").textContent = "";
    }
    refreshSend();
    updateHint();
  }

  async function loadImage(file) {
    const url = URL.createObjectURL(file);
    try {
      const img = new Image();
      await new Promise((res, rej) => {
        img.onload = res;
        img.onerror = rej;
        img.src = url;
      });
      return img;
    } finally {
      // The bitmap is decoded; the object URL can go.
      setTimeout(() => URL.revokeObjectURL(url), 0);
    }
  }

  async function attachFile(file, label) {
    if (!file || !file.type.startsWith("image/")) return;
    try {
      const img = await loadImage(file);
      const scale = Math.min(1, 1600 / Math.max(img.width, img.height || 1));
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(img.width * scale));
      canvas.height = Math.max(1, Math.round(img.height * scale));
      canvas.getContext("2d").drawImage(img, 0, 0, canvas.width, canvas.height);
      // JPEG keeps a 4K screenshot under a sane payload size. Vision does not
      // need lossless here; the Slint shell sends originals.
      const url = canvas.toDataURL("image/jpeg", 0.92);
      const head = url.slice(0, url.indexOf(","));
      const mime = head.slice(5, head.indexOf(";"));
      const b64 = url.slice(url.indexOf(",") + 1);
      const d = await ipc("attach_image", { mime, b64, label });
      setPending(d.pending);
    } catch (e) {
      showError(e);
    }
  }

  // --------------------------------------------------------------- composer
  const draft = $("#draft");
  const send = $("#send");
  const commandMenu = $("#command-menu");
  const commandList = $("#command-list");
  const fileMenu = $("#file-menu");
  const fileList = $("#file-list");

  const COMMANDS = [
    { name: "help", desc: "Show this command list" },
    { name: "new", desc: "Start a new chat" },
    { name: "team", args: "goal", desc: "Autonomously build a goal with a subagent team" },
    { name: "window", desc: "Open this chat in a separate window" },
    { name: "clear", desc: "Clear the current chat" },
    { name: "compact", desc: "Summarize older turns to free context" },
    { name: "checkpoint", desc: "Write a resumable brief for this chat" },
    { name: "resume", args: "new", desc: "Continue from this chat's checkpoint (add new for a fresh chat)" },
    { name: "search", args: "query", desc: "Search the web first" },
    { name: "context", desc: "Inspect the last prompt budget" },
    { name: "plan", desc: "Toggle read-only planning phase" },
    { name: "agents", desc: "List project agents" },
    { name: "agent", args: "id", desc: "Select a primary project agent" },
    { name: "plugins", desc: "List local plugins" },
    { name: "plugin", args: "enable|disable id", desc: "Enable or disable a local plugin" },
    { name: "trust", desc: "Trust committed project hooks and permissions" },
    { name: "untrust", desc: "Revoke project hook trust" },
    { name: "think", desc: "Toggle model reasoning (on by default)" },
    { name: "undo", desc: "Undo the last applied patch" },
    { name: "rewind", args: "[both|code|chat] [turns]", desc: "Restore files, history, or both" },
    { name: "revert", args: "turns", desc: "Revert the last turn's files and messages" },
    { name: "redo", desc: "Redo the last reverted turn" },
    { name: "turns", desc: "List turns for rollback" },
    { name: "git", desc: "Show git status and diff --stat" },
    { name: "memory", desc: "Show project memory and the brief path" },
    { name: "brief", args: "set text", desc: "Show the project brief or set it" },
    { name: "remember", args: "text", desc: "Save a note to project memory" },
    { name: "stop", desc: "Stop the current answer" },
    { name: "web", desc: "Toggle web search" },
    { name: "voice", desc: "Open the Voice tab" },
    { name: "models", desc: "Open the Models tab" },
    { name: "settings", desc: "Open Settings" },
  ];

  function renderMissions() {
    const box = $("#mission-queue");
    if (!box) return;
    box.replaceChildren();
    if (!state.missions.length) {
      const empty = document.createElement("div");
      empty.className = "meta";
      empty.textContent = "no unfinished missions";
      box.append(empty);
    }
    for (const item of state.missions) {
      const row = document.createElement("div");
      row.className = "mission-queue-row";
      const title = document.createElement("div");
      title.className = "mission-queue-title";
      title.textContent = item.title || item.chat;
      const meta = document.createElement("div");
      meta.className = "mission-queue-meta";
      meta.textContent = `${item.project_name} · ${item.pending_steps} step(s) · ${
        item.pending_features
      } feature(s) · ${item.goal}`;
      row.append(title, meta);
      box.append(row);
    }
    const run = $("#mission-run");
    const stop = $("#mission-stop");
    const refresh = $("#mission-refresh");
    if (run) run.disabled = state.missionQueueRunning || !state.missions.length;
    if (stop) stop.disabled = !state.missionQueueRunning;
    if (refresh) refresh.disabled = state.missionQueueRunning;
  }

  function refreshMissions() {
    return ipc("missions")
      .then((d) => {
        state.missions = d.missions || [];
        renderMissions();
      })
      .catch(showError);
  }

  function sleep(ms) {
    return new Promise((resolve) => window.setTimeout(resolve, ms));
  }

  async function waitForQueueTurn() {
    const started = Date.now();
    let sawGenerating = false;
    while (state.missionQueueRunning) {
      if (state.generating) sawGenerating = true;
      else if (sawGenerating) return true;
      else if (Date.now() - started > 15_000) return false;
      if (Date.now() - started > 6 * 60 * 60 * 1000) return false;
      await sleep(500);
    }
    return false;
  }

  async function runMissionQueue() {
    if (state.missionQueueRunning) return;
    if (state.generating) {
      setStatus("mission queue needs an idle turn", "stop the current turn first");
      return;
    }
    await refreshMissions();
    if (!state.missions.length) {
      setStatus("mission queue empty", "no unfinished missions");
      return;
    }
    if (!state.ready) {
      setStatus("mission queue needs a server", "start a model server first");
      return;
    }
    const queue = state.missions.slice();
    state.missionQueueRunning = true;
    renderMissions();
    let ran = 0;
    let skipped = 0;
    for (let index = 0; index < queue.length; index++) {
      if (!state.missionQueueRunning) break;
      const item = queue[index];
      setStatus(
        `mission queue ${index + 1}/${queue.length}`,
        item.title || item.goal
      );
      try {
        applyProject(await ipc("open_project", { id: item.project }));
        applyChatState(await ipc("open_chat", { id: item.chat }));
        sendPrompt(
          item.resume ||
            `Mission mode: resume the unfinished mission. Goal: ${item.goal}.`
        );
        const finished = await waitForQueueTurn();
        if (finished) ran += 1;
        else skipped += 1;
      } catch (error) {
        skipped += 1;
        setStatus("mission queue error", error.message || String(error));
      }
      await refreshMissions();
    }
    state.missionQueueRunning = false;
    renderMissions();
    setStatus(
      "mission queue finished",
      `${ran} ran, ${skipped} skipped`
    );
  }

  function stopMissionQueue() {
    if (!state.missionQueueRunning) return;
    state.missionQueueRunning = false;
    setStatus(
      "mission queue stopping",
      "the current mission will finish; no new mission will start"
    );
    renderMissions();
  }

  function renderReaProviders() {
    const box = $("#rea-providers");
    if (!box) return;
    box.replaceChildren();
    if (!state.reaProviders.length) {
      const empty = document.createElement("div");
      empty.className = "meta";
      empty.textContent = "no provider detection yet";
      box.append(empty);
      return;
    }
    for (const provider of state.reaProviders) {
      const row = document.createElement("div");
      row.className = "rea-row";
      const main = document.createElement("div");
      main.className = "rea-row-main";
      const name = document.createElement("div");
      name.className = `rea-name ${provider.found ? "rea-found" : "rea-missing"}`;
      name.textContent = `${provider.name} · ${provider.found ? "found" : "not found"}`;
      const meta = document.createElement("div");
      meta.className = "rea-meta";
      meta.textContent = provider.path || (provider.commands || []).join(", ");
      main.append(name, meta);
      row.append(main);
      box.append(row);
    }
  }

  function refreshReaProviders() {
    return ipc("rea_providers")
      .then((d) => {
        state.reaProviders = d.providers || [];
        renderReaProviders();
      })
      .catch(showError);
  }

  function renderReaEvidence() {
    const box = $("#rea-evidence");
    if (!box) return;
    box.replaceChildren();
    if (!state.reaEvidence.length) {
      const empty = document.createElement("div");
      empty.className = "meta";
      empty.textContent = "no REA evidence in this project yet";
      box.append(empty);
      return;
    }
    for (const entry of state.reaEvidence) {
      const row = document.createElement("div");
      row.className = "rea-row";
      const main = document.createElement("div");
      main.className = "rea-row-main";
      const name = document.createElement("div");
      name.className = "rea-name";
      name.textContent = `${entry.id} · ${entry.tool || "evidence"}`;
      const meta = document.createElement("div");
      meta.className = "rea-meta";
      meta.textContent = `${entry.bytes} B · ${entry.target || "(target)"} · ${
        entry.summary || ""
      }`;
      main.append(name, meta);
      const inspect = document.createElement("button");
      inspect.className = "ghost";
      inspect.textContent = "inspect";
      inspect.addEventListener("click", () => {
        draft.value = `Call mcp__rea__inspect_analysis_view with {"source":{"kind":"retained-evidence","evidence_id":"${entry.id}"}} and summarize coverage, limitations and explicit unknowns.`;
        activate("chat");
        draft.focus();
        setStatus("REA evidence prompt ready", entry.id);
      });
      row.append(main, inspect);
      box.append(row);
    }
  }

  function refreshReaEvidence() {
    return ipc("rea_evidence")
      .then((d) => {
        state.reaEvidence = d.evidence || [];
        renderReaEvidence();
      })
      .catch(showError);
  }

  function pickReaTarget(kind) {
    ipc("pick_rea_target", { kind })
      .then((d) => {
        if (d.cancelled || !d.path) return;
        const input = document.querySelector('[data-field="rea_target"]');
        if (!input) return;
        input.value = d.path;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        input.dispatchEvent(new Event("change", { bubbles: true }));
      })
      .catch(showError);
  }

  let commandsOpen = false;
  let commandIndex = 0;
  let commandMatches = [];

  function commandFilter() {
    const value = draft.value;
    if (!/^\/[a-z0-9/_-]*$/i.test(value)) return [];
    const query = value.slice(1).toLowerCase();
    const custom = state.customCommands.map((command) => {
      const meta = [
        command.agent ? `agent ${command.agent}` : "",
        command.model ? `model ${command.model}` : "",
      ].filter(Boolean).join(" | ");
      return {
        name: command.name,
        args: "…",
        desc: [command.description || "custom command", meta].filter(Boolean).join(" | "),
      };
    });
    const all = [
      ...COMMANDS,
      ...custom.filter((item) => !COMMANDS.some((builtin) => builtin.name === item.name)),
    ];
    return all.filter((command) => command.name.toLowerCase().startsWith(query));
  }

  function paintCommandActive() {
    [...commandList.children].forEach((el, index) => {
      el.classList.toggle("is-active", index === commandIndex);
      el.setAttribute("aria-selected", index === commandIndex ? "true" : "false");
    });
    const active = commandList.children[commandIndex];
    if (active && active.scrollIntoView) active.scrollIntoView({ block: "nearest" });
  }

  function closeCommands() {
    commandsOpen = false;
    commandMenu.hidden = true;
  }

  function chooseCommand(index) {
    const command = commandMatches[index];
    if (!command) return;
    draft.value = `/${command.name}${command.args ? " " : ""}`;
    closeCommands();
    draft.focus();
    refreshSend();
    updateHint();
    // Commands with arguments stay in the composer; commands without
    // arguments run the same path as pressing Enter.
    if (!command.args) send.click();
  }

  function renderCommands(matches) {
    commandMatches = matches;
    if (!matches.length) {
      closeCommands();
      return;
    }
    commandsOpen = true;
    commandMenu.hidden = false;
    commandIndex = Math.max(0, Math.min(commandIndex, matches.length - 1));
    commandList.replaceChildren();
    matches.forEach((command, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "command";
      button.setAttribute("role", "option");
      button.setAttribute("aria-selected", "false");

      const name = document.createElement("span");
      name.className = "command-name";
      name.textContent = `/${command.name}`;
      button.append(name);

      if (command.args) {
        const args = document.createElement("span");
        args.className = "command-args";
        args.textContent = command.args;
        button.append(args);
      }

      const desc = document.createElement("span");
      desc.className = "command-desc";
      desc.textContent = command.desc;
      button.append(desc);

      button.addEventListener("mousedown", (event) => {
        event.preventDefault();
        chooseCommand(index);
      });
      button.addEventListener("mouseenter", () => {
        commandIndex = index;
        paintCommandActive();
      });
      commandList.append(button);
    });
    paintCommandActive();
  }

  function updateCommands() {
    const matches = commandFilter();
    if (!matches.length) {
      closeCommands();
      return;
    }
    closeFiles();
    commandIndex = 0;
    renderCommands(matches);
  }

  let fileOpen = false;
  let fileIndex = 0;
  let fileMatches = [];

  function closeFiles() {
    fileOpen = false;
    fileMenu.hidden = true;
  }

  function loadWorkspaceFiles() {
    if (!state.code) {
      state.workspaceFiles = [];
      state.workspaceLoaded = true;
      return Promise.resolve();
    }
    return ipc("workspace_files")
      .then((d) => {
        state.workspaceFiles = d.files || [];
        state.workspaceTruncated = !!d.truncated;
        state.workspace = d.root || state.workspace;
        state.workspaceLoaded = true;
        state.workspaceError = false;
      })
      .catch(() => {
        state.workspaceFiles = [];
        state.workspaceTruncated = false;
        state.workspaceLoaded = true;
        state.workspaceError = true;
      });
  }

  function paintFileActive() {
    [...fileList.children].forEach((el, index) => {
      el.classList.toggle("is-active", index === fileIndex);
      el.setAttribute("aria-selected", index === fileIndex ? "true" : "false");
    });
    const active = fileList.children[fileIndex];
    if (active && active.scrollIntoView) active.scrollIntoView({ block: "nearest" });
  }

  function chooseFile(index) {
    const path = fileMatches[index];
    if (!path) return;
    const before = draft.value.slice(0, draft.selectionStart);
    const match = before.match(/(^|\s)@([^\s]*)$/);
    if (!match) {
      closeFiles();
      return;
    }
    const at = before.length - match[2].length - 1;
    const after = draft.value.slice(draft.selectionStart);
    draft.value = `${draft.value.slice(0, at)}@${path} ${after}`;
    const caret = at + path.length + 2;
    closeFiles();
    draft.focus();
    draft.setSelectionRange(caret, caret);
    refreshSend();
    updateHint();
  }

  function updateFiles() {
    if (!state.code) {
      closeFiles();
      return;
    }
    const before = draft.value.slice(0, draft.selectionStart);
    const match = before.match(/(^|\s)@([^\s]*)$/);
    if (!match) {
      closeFiles();
      return;
    }
    if (!state.workspaceLoaded) {
      loadWorkspaceFiles().then(updateFiles);
      if (!state.workspaceFiles.length) return;
    }
    if (!state.workspaceFiles.length) {
      closeCommands();
      fileMatches = [];
      fileIndex = 0;
      fileOpen = true;
      fileMenu.hidden = false;
      fileList.replaceChildren();
      const note = document.createElement("div");
      note.className = "command is-empty";
      note.textContent = state.workspaceError
        ? "workspace unavailable"
        : "this project folder is empty";
      fileList.append(note);
      return;
    }
    const query = match[2].toLowerCase();
    const matches = state.workspaceFiles
      .filter((path) => path.toLowerCase().includes(query))
      .sort((a, b) => {
        const aa = a.toLowerCase().startsWith(query) ? 0 : 1;
        const bb = b.toLowerCase().startsWith(query) ? 0 : 1;
        return aa - bb || a.length - b.length || a.localeCompare(b);
      })
      .slice(0, 12);
    if (!matches.length) {
      closeFiles();
      return;
    }
    closeCommands();
    fileMatches = matches;
    fileIndex = 0;
    fileOpen = true;
    fileMenu.hidden = false;
    fileList.replaceChildren();
    matches.forEach((path, index) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "command";
      button.setAttribute("role", "option");
      button.setAttribute("aria-selected", "false");
      const name = document.createElement("span");
      name.className = "command-name";
      name.textContent = `@${path}`;
      button.append(name);
      button.addEventListener("mousedown", (event) => {
        event.preventDefault();
        chooseFile(index);
      });
      button.addEventListener("mouseenter", () => {
        fileIndex = index;
        paintFileActive();
      });
      fileList.append(button);
    });
    paintFileActive();
  }

  // ------------------------------------------------ modes + primary agents
  // Build/Plan are a mode on top of the current primary agent, matching the
  // common shape of OpenCode, Claude Code and Codex without adding any text to
  // the model prompt. Agent bodies stay server-side and load only when used.
  function primaryAgentEntries() {
    return (Array.isArray(state.customAgents) ? state.customAgents : []).filter(
      (agent) =>
        agent &&
        agent.id &&
        !agent.hidden &&
        (agent.mode === "primary" || agent.mode === "all")
    );
  }

  function agentEntries() {
    const entries = [
      {
        id: "build",
        label: "Build",
        kind: "build",
        detail: "edit files and run tools",
      },
      {
        id: "plan",
        label: "Plan",
        kind: "plan",
        detail: state.code ? "read-only planning" : "requires code mode",
        disabled: !state.code,
        title: state.code ? "Inspect and plan without writing" : "Enable code mode first",
      },
    ];
    for (const agent of primaryAgentEntries()) {
      const detail = agent.description || "primary agent";
      entries.push({
        id: agent.id,
        label: agent.id,
        kind: "agent",
        detail,
        disabled: !state.code,
        title: [
          agent.description || "",
          agent.model ? `model: ${agent.model}` : "",
          agent.permission_mode ? `permissions: ${agent.permission_mode}` : "",
          state.code ? "" : "Enable code mode first",
        ]
          .filter(Boolean)
          .join("\n"),
      });
    }
    return entries;
  }

  function activeAgentId() {
    if (state.plan) return "plan";
    return state.currentAgent || "build";
  }

  function renderAgentPicker() {
    const button = $("#agent-picker");
    const menu = $("#agent-menu");
    if (!button || !menu) return;
    const entries = agentEntries();
    const activeId = activeAgentId();
    const active = entries.find((entry) => entry.id === activeId);
    const label = $("#agent-picker-label");
    if (label) {
      label.textContent =
        state.plan && state.currentAgent && state.currentAgent !== "build"
          ? `Plan · ${state.currentAgent}`
          : active
            ? active.label
            : state.currentAgent || "Build";
    }
    button.classList.toggle("is-plan", !!state.plan);
    button.classList.toggle(
      "is-agent",
      !state.plan && !!state.currentAgent && state.currentAgent !== "build"
    );
    button.setAttribute("aria-expanded", menu.hidden ? "false" : "true");
    button.title = state.plan
      ? "Plan mode: read-only. Shift+Tab switches mode."
      : "Switch mode or primary agent (Shift+Tab)";

    menu.replaceChildren();
    const groups = [
      {
        title: "mode",
        items: entries.filter((entry) => entry.kind === "build" || entry.kind === "plan"),
      },
      {
        title: "agents",
        items: entries.filter((entry) => entry.kind === "agent"),
      },
    ];
    for (const group of groups) {
      if (!group.items.length) continue;
      const head = document.createElement("div");
      head.className = "agent-menu-head";
      head.textContent = group.title;
      menu.append(head);
      for (const entry of group.items) {
        const item = document.createElement("button");
        item.type = "button";
        item.className =
          "agent-item" +
          (entry.id === activeId ? " is-active" : "") +
          (entry.kind === "plan" ? " is-plan" : "");
        item.disabled = !!entry.disabled;
        item.setAttribute("role", "option");
        item.setAttribute("aria-selected", entry.id === activeId ? "true" : "false");
        if (entry.title) item.title = entry.title;
        const name = document.createElement("span");
        name.className = "agent-item-label";
        name.textContent = entry.label;
        const detail = document.createElement("span");
        detail.className = "agent-item-detail";
        detail.textContent = entry.detail;
        item.append(name, detail);
        item.addEventListener("click", () => chooseAgentEntry(entry));
        menu.append(item);
      }
    }
  }

  function closeAgentMenu() {
    const menu = $("#agent-menu");
    if (!menu) return;
    menu.hidden = true;
    $("#agent-picker")?.setAttribute("aria-expanded", "false");
  }

  function toggleAgentMenu() {
    const menu = $("#agent-menu");
    if (!menu) return;
    if (!menu.hidden) {
      closeAgentMenu();
      return;
    }
    renderAgentPicker();
    menu.hidden = false;
    $("#agent-picker")?.setAttribute("aria-expanded", "true");
  }

  async function chooseAgentEntry(entry) {
    if (!entry) return;
    closeAgentMenu();
    if (entry.disabled) {
      flashComposerHint(
        entry.kind === "plan"
          ? "Enable code mode to use Plan."
          : "Enable code mode to switch agents."
      );
      return;
    }
    if (entry.id === activeAgentId()) return;
    try {
      if (entry.kind === "plan") {
        const d = await ipc("set_plan", { on: true });
        state.plan = !!d.plan;
        setStatus("planning phase", "read-only inspection");
      } else {
        if (state.plan) {
          const d = await ipc("set_plan", { on: false });
          state.plan = !!d.plan;
        }
        if (entry.kind === "build") {
          if (state.currentAgent !== "build") {
            const d = await ipc("set_agent", { id: "build" });
            state.currentAgent = d.current_agent || "build";
            setStatus(d.status, d.detail);
          } else {
            setStatus("editing phase", "");
          }
        } else {
          const d = await ipc("set_agent", { id: entry.id });
          state.currentAgent = d.current_agent || entry.id;
          setStatus(d.status, d.detail);
        }
      }
      renderAgentPicker();
      updateHint();
    } catch (e) {
      showError(e);
      renderAgentPicker();
    }
  }

  function cycleAgent() {
    if (!state.code) {
      flashComposerHint("Enable code mode to switch between Build, Plan and agents.");
      return;
    }
    const entries = agentEntries().filter((entry) => !entry.disabled);
    if (entries.length < 2) {
      flashComposerHint("Only Build is available in this project.");
      return;
    }
    const activeId = activeAgentId();
    const index = entries.findIndex((entry) => entry.id === activeId);
    const next = entries[(index + 1) % entries.length] || entries[0];
    chooseAgentEntry(next);
  }

  function flashComposerHint(text) {
    $("#hint").textContent = text;
  }

  function runLocalCommand(text) {
    if (!text.startsWith("/")) return false;
    const [command, ...rest] = text.split(/\s+/);
    if (command === "/search") {
      if (!rest.length) {
        flashComposerHint("Usage: /search <query>");
        return true;
      }
      return false;
    }
    if (command === "/clear" || command === "/compact") return false;

    if (command === "/help") {
      draft.value = "/";
      updateCommands();
      draft.focus();
      return true;
    }
    if (command === "/context") {
      draft.value = "";
      closeCommands();
      openContext();
      return true;
    }
    if (command === "/plan") {
      draft.value = "";
      closeCommands();
      ipc("set_plan", { on: !state.plan })
        .then((d) => {
          state.plan = !!d.plan;
          setStatus(state.plan ? "planning phase" : "editing phase", state.plan ? "read-only inspection" : "");
          renderAgentPicker();
          updateHint();
        })
        .catch(showError);
      return true;
    }
    if (command === "/agents") {
      draft.value = "";
      closeCommands();
      ipc("agents")
        .then((d) => {
          renderTranscript(d.entries);
          setStatus(d.status, d.detail);
          activate("chat");
        })
        .catch(showError);
      return true;
    }
    if (command === "/agent") {
      if (!rest.length) {
        flashComposerHint("Usage: /agent <id>");
        return true;
      }
      draft.value = "";
      closeCommands();
      ipc("set_agent", { id: rest[0] })
        .then((d) => {
          state.currentAgent = d.current_agent || "build";
          setStatus(d.status, d.detail);
          renderAgentPicker();
          updateHint();
        })
        .catch(showError);
      return true;
    }
    if (command === "/think") {
      draft.value = "";
      closeCommands();
      ipc("set_think", { on: !state.think })
        .then((d) => {
          state.think = !!d.think;
          setStatus(
            state.think ? "thinking on" : "thinking off",
            state.think ? "full reasoning pass" : "answers without a reasoning pass"
          );
          updateHint();
        })
        .catch(showError);
      return true;
    }
    if (command === "/undo") {
      draft.value = "";
      closeCommands();
      ipc("undo_patch")
        .then((d) => setStatus("undone", d.path || ""))
        .catch(showError);
      return true;
    }
    if (command === "/new") {
      draft.value = "";
      closeCommands();
      newChat();
      return true;
    }
    if (command === "/window") {
      draft.value = "";
      closeCommands();
      ipc("open_chat_window", state.chatId ? { id: state.chatId } : {})
        .then((d) => setStatus(d.status, d.detail || ""))
        .catch(showError);
      return true;
    }
    if (command === "/stop") {
      draft.value = "";
      if (state.generating) ipc("stop").catch(showError);
      else flashComposerHint("Nothing is generating.");
      return true;
    }
    if (command === "/web") {
      draft.value = "";
      $("#web").click();
      return true;
    }
    if (command === "/voice" || command === "/models" || command === "/settings") {
      draft.value = "";
      closeCommands();
      activate(command.slice(1));
      return true;
    }

    if (state.customCommands.some((item) => `/${item.name}` === command)) return false;

    const known = COMMANDS.some((item) => `/${item.name}` === command);
    if (!known) {
      flashComposerHint("Unknown command. Type / for the list.");
      return true;
    }
    return false;
  }

  function refreshSend() {
    if (state.compacting && !state.generating) {
      send.disabled = true;
      send.textContent = "...";
      send.classList.remove("stop");
      return;
    }
    const has = draft.value.trim() !== "" || !!state.pending;
    send.disabled = !(state.generating || has);
    send.textContent = state.generating ? "Stop" : "^";
    send.classList.toggle("stop", state.generating);
  }

  function updateHint() {
    const text = draft.value.trim();
    let hint;
    if (state.dragging) {
      hint = "Drop the image to attach it.";
    } else if (state.pending) {
      hint = text ? state.modelName : "Attached. Enter sends.";
    } else if (text) {
      hint = state.modelName;
    } else if (state.plan && state.code) {
      const repo = String(state.workspace || "").split(/[\\/]/).filter(Boolean).pop() || "workspace";
      hint = `plan | ${repo} | read-only | shift+tab mode | / commands`;
    } else if (state.code) {
      const repo = String(state.workspace || "").split(/[\\/]/).filter(Boolean).pop() || "workspace";
      const think = state.think ? "think on" : "think off";
      hint = `code | ${repo} | ${think} | shift+tab mode | / commands`;
    } else {
      hint = state.vision
        ? "Ask anything, drop an image, or type / for commands."
        : "Ask anything, or type / for commands. Enter sends.";
    }
    $("#hint").textContent = hint;
  }

  function setDragging(on) {
    state.dragging = !!on;
    document.body.classList.toggle("is-dragging", state.dragging);
    updateHint();
  }

  draft.addEventListener("input", () => {
    refreshSend();
    updateHint();
    updateCommands();
    updateFiles();
  });

  draft.addEventListener("keydown", (e) => {
    if (e.key === "Tab" && e.shiftKey && !e.isComposing) {
      e.preventDefault();
      cycleAgent();
      return;
    }
    if (fileOpen) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        fileIndex = (fileIndex + 1) % fileMatches.length;
        paintFileActive();
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        fileIndex = (fileIndex - 1 + fileMatches.length) % fileMatches.length;
        paintFileActive();
        return;
      }
      if (e.key === "Tab" || e.key === "Enter") {
        e.preventDefault();
        chooseFile(fileIndex);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        closeFiles();
        return;
      }
    }
    if (commandsOpen) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        commandIndex = (commandIndex + 1) % commandMatches.length;
        paintCommandActive();
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        commandIndex = (commandIndex - 1 + commandMatches.length) % commandMatches.length;
        paintCommandActive();
        return;
      }
      if (e.key === "Tab" || e.key === "Enter") {
        e.preventDefault();
        chooseCommand(commandIndex);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        closeCommands();
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send.click();
    }
  });

  draft.addEventListener("blur", () => {
    closeCommands();
    closeFiles();
  });

  function sendPrompt(text, fromTeam = false) {
    ipc("send", { text })
      .then((d) => {
        if (!fromTeam) draft.value = "";
        setPending(null);
        setGenerating(!!d.generating);
        state.chatId = d.chat_id || state.chatId;
        renderTranscript(d.entries);
        setSession(d.session);
        setLastCompaction(d.last_compaction);
        setStatus(d.status, d.detail);
        setChats(d.chats);
        if (state.teamChat) activate("team");
        else if (!fromTeam) activate("chat");
      })
      .catch(showError);
  }

  send.addEventListener("click", () => {
    if (state.generating) {
      state.stopping = true;
      paintClock();
      setStatus("stopping", "waiting for the server to end the turn");
      ipc("stop").catch(showError);
      return;
    }

    const text = draft.value.trim();
    if (!text && !state.pending) return;
    if (runLocalCommand(text)) {
      refreshSend();
      updateHint();
      return;
    }
    closeCommands();
    sendPrompt(text);
  });

  function finishNewChat(d) {
    applyProject(d);
    draft.value = "";
    setPending(null);
    setGenerating(false);
    activate("chat");
  }

  function newChat() {
    ipc("new_chat").then(finishNewChat).catch(showError);
  }

  function newChatInProject() {
    if (!state.project) {
      newChat();
      return;
    }
    ipc("new_chat_in_project", { id: state.project })
      .then(finishNewChat)
      .catch(showError);
  }

  function setDefaultProject() {
    if (!state.project) return;
    ipc("set_default_project", { id: state.project })
      .then(applyProject)
      .catch(showError);
  }

  function togglePinProject() {
    if (!state.project) return;
    ipc("toggle_pin_project", { id: state.project })
      .then(applyProject)
      .catch(showError);
  }

  function mergeWorkspace() {
    const project = state.projects.find((item) => item.id === state.project);
    if (!project || !project.parent) return;
    const parent = state.projects.find((item) => item.id === project.parent);
    const target = parent ? parent.name : "its parent";
    if (
      !confirm(
        `Merge ${project.branch || "this workspace"} into ${target}?\n\nBoth worktrees must be clean; conflicts are aborted.`
      )
    ) {
      return;
    }
    ipc("merge_workspace", { id: project.id })
      .then((d) => {
        if (d.run) applyProject(d.run);
        setStatus(
          d.merged ? "workspace merged" : "workspace already merged",
          d.detail || (d.commit ? `commit ${d.commit}` : "")
        );
      })
      .catch(showError);
  }

  function removeProject() {
    const project = state.projects.find((item) => item.id === state.project);
    if (!project || project.default) return;
    if (project.parent) {
      if (
        !confirm(
          `Delete workspace "${project.name}"?\n\nThis removes its Git worktree. Uncommitted changes will block removal.`
        )
      ) {
        return;
      }
      ipc("remove_workspace", { id: project.id })
        .then(applyProject)
        .catch(showError);
      return;
    }
    if (
      !confirm(
        `Remove "${project.name}" from the project list?\n\nThe folder and its chats are kept on disk.`
      )
    ) {
      return;
    }
    ipc("remove_project", { id: project.id })
      .then(applyProject)
      .catch(showError);
  }

  $("#new-chat").addEventListener("click", newChat);
  $("#new-window").addEventListener("click", () => {
    ipc("open_chat_window", state.chatId ? { id: state.chatId } : {})
      .then((d) => setStatus(d.status, d.detail || ""))
      .catch(showError);
  });
  $("#new-split").addEventListener("click", () => {
    ipc("open_chat_window", state.chatId ? { id: state.chatId, tile: true } : { tile: true })
      .then((d) => setStatus(d.status, d.detail || ""))
      .catch(showError);
  });
  $("#project-new-chat")?.addEventListener("click", newChatInProject);
  $("#project-default")?.addEventListener("click", setDefaultProject);
  $("#project-pin")?.addEventListener("click", togglePinProject);
  $("#project-merge")?.addEventListener("click", mergeWorkspace);
  $("#project-remove")?.addEventListener("click", removeProject);
  $("#open-project").addEventListener("click", pickProject);
  $("#settings-open-project").addEventListener("click", pickProject);

  $("#pending-clear").addEventListener("click", () => {
    ipc("clear_image").then(() => setPending(null)).catch(showError);
  });

  $("#agent-picker").addEventListener("click", (event) => {
    event.stopPropagation();
    toggleAgentMenu();
  });

  addEventListener("click", (event) => {
    const menu = $("#agent-menu");
    const picker = $("#agent-picker");
    if (!menu || menu.hidden) return;
    if (menu.contains(event.target) || picker?.contains(event.target)) return;
    closeAgentMenu();
  });

  $("#web").addEventListener("click", (e) => {
    state.web = !state.web;
    e.currentTarget.classList.toggle("is-on", state.web);
    ipc("set_web", { on: state.web }).catch(showError);
  });

  $("#mcp").addEventListener("click", (e) => {
    const on = !state.mcp;
    state.mcp = on;
    e.currentTarget.classList.toggle("is-on", on);
    ipc("set_mcp", { on })
      .then((d) => {
        state.mcp = !!d.mcp;
        $("#mcp").classList.toggle("is-on", state.mcp);
        const names = d.servers || [];
        const n = names.length;
        $("#mcp").title = state.mcp
          ? `MCP on: ${n} server(s) — ${names.join(", ")}`
          : "offer the configured MCP servers' tools in this session";
        setStatus(state.mcp ? `mcp on: ${n} server(s)` : "mcp off", "");
      })
      .catch(showError);
  });

  $("#rea-toggle").addEventListener("change", (e) => {
    ipc("set_rea", { on: e.currentTarget.checked })
      .then(applyRea)
      .catch(showError);
  });

  $("#code").addEventListener("click", () => {
    const on = !state.code;
    if (on && !String(state.workspace || "").trim()) {
      pickProject();
      return;
    }
    ipc("set_code", { on })
      .then((d) => {
        state.code = !!d.code;
        if (!state.code) state.plan = false;
        state.workspace = d.workspace || "";
        state.settings.workspace = state.workspace;
        state.settings.code = state.code;
        $("#code").classList.toggle("is-on", state.code);
        state.workspaceLoaded = false;
        window.__ps.codeWorkspaceReset?.();
        if (state.code) loadWorkspaceFiles();
        renderAgentPicker();
        updateHint();
        if (!state.code) setStatus("code mode off", "");
        else setStatus("code mode on", `workspace: ${state.workspace}`);
      })
      .catch(showError);
  });

  $("#refresh-models").addEventListener("click", () => {
    ipc("refresh_models")
      .then((d) => setModels(d.models))
      .catch(showError);
  });

  $("#hf-search-button")?.addEventListener("click", searchHf);
  $("#hf-query")?.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      searchHf();
    }
  });
  $("#hf-cancel")?.addEventListener("click", () => {
    if (!state.hfDownloading) return;
    hfStatus("cancelling download; the partial file is kept for resume...");
    const button = $("#hf-cancel");
    if (button) button.disabled = true;
    ipc("hf_cancel").catch((error) => hfStatus(error.message, true));
  });

  $("#move-cancel")?.addEventListener("click", closeMoveChat);
  $("#new-workspace")?.addEventListener("click", openWorkspaceModal);
  $("#workspace-cancel")?.addEventListener("click", closeWorkspaceModal);
  $("#workspace-create")?.addEventListener("click", createWorkspace);
  $("#workspace-name")?.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      createWorkspace();
    }
  });

  for (const id of ["start-server", "stop-server", "external"]) {
    $(`#${id}`).addEventListener("click", () => {
      const cmd = id === "start-server" ? "start_server" : id === "stop-server" ? "stop_server" : "launch_external";
      ipc(cmd)
        .then((d) => {
          if (d && d.server) onServer(d.server);
          activate("chat");
        })
        .catch(showError);
    });
  }

  for (const input of $$("[data-field]")) {
    input.addEventListener("input", saveSettingsSoon);
    input.addEventListener("change", saveSettingsSoon);
    input.addEventListener("blur", saveSettingsSoon);
  }

  document
    .querySelector('[data-field="team_edge_plan"]')
    ?.addEventListener("change", (event) => {
      const teamEdge = $("#team-edge");
      if (teamEdge) teamEdge.checked = !!event.target.checked;
    });

  $("#mission-refresh")?.addEventListener("click", refreshMissions);
  $("#mission-run")?.addEventListener("click", runMissionQueue);
  $("#mission-stop")?.addEventListener("click", stopMissionQueue);
  $("#rea-providers-refresh")?.addEventListener("click", refreshReaProviders);
  $("#rea-evidence-refresh")?.addEventListener("click", refreshReaEvidence);
  $("#rea-pick-file")?.addEventListener("click", () => pickReaTarget("file"));
  $("#rea-pick-folder")?.addEventListener("click", () => pickReaTarget("folder"));

  let toastTimer = 0;
  function hideToast() {
    window.clearTimeout(toastTimer);
    const el = $("#toast");
    if (el) el.hidden = true;
  }
  $("#toast")?.addEventListener("click", hideToast);
  function showToast(text, kind = "", ms = 4000) {
    const el = $("#toast");
    if (!el) return;
    el.textContent = text;
    el.className = "toast" + (kind ? " is-" + kind : "");
    el.hidden = false;
    window.clearTimeout(toastTimer);
    if (ms > 0) toastTimer = window.setTimeout(hideToast, ms);
  }

  function showError(e) {
    const msg = e && e.message ? e.message : String(e);
    setStatus("error", msg);
    showToast(msg, "error", 8000);
  }

  // --------------------------------------------------------------- chat actions
  function applyChatState(d) {
    state.chatId = d.chat_id || "";
    setGenerating(false);
    renderTranscript(d.entries || []);
    setSession(d.session);
    setMeter(d.meter);
    setLastCompaction(d.last_compaction);
    setStatus(undefined, d.detail);
    setChats(state.chats);
    activate(state.teamChat ? "team" : "chat");
  }

  function openChat(id) {
    ipc("open_chat", { id })
      .then((d) => {
        applyChatState(d);
        if (d.resume_mission) {
          window.setTimeout(() => sendPrompt(d.resume_mission), 500);
        }
      })
      .catch(showError);
  }

  function selectModel(path, switchPage = true) {
    return ipc("pick_model", { path }).then((d) => {
      setModel(d.sel_model, d.model_name);
      onServer(d.server);
      if (switchPage) activate("chat");
    });
  }

  function pickModel(path) {
    selectModel(path).catch(showError);
  }

  // --------------------------------------------------------------- paste / drop
  document.addEventListener("paste", (e) => {
    const items = e.clipboardData ? [...e.clipboardData.items] : [];
    for (const item of items) {
      if (item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) {
          e.preventDefault();
          attachFile(file, "pasted image");
          return;
        }
      }
    }
  });

  addEventListener("dragover", (e) => {
    const items = e.dataTransfer ? Array.from(e.dataTransfer.items) : [];
    if (items.some((i) => i.kind === "file")) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
      setDragging(true);
    }
  });

  addEventListener("dragleave", (e) => {
    if (!e.relatedTarget) setDragging(false);
  });

  addEventListener("drop", (e) => {
    const files = e.dataTransfer ? Array.from(e.dataTransfer.files) : [];
    if (!files.length) return;
    // Even a non-image drop must be swallowed: WebView2 otherwise navigates
    // the page to file:///... and the whole SPA is gone.
    e.preventDefault();
    setDragging(false);

    const file = files[0];
    if (!file.type.startsWith("image/")) {
      setStatus("not an image", "PNG, JPEG, BMP or GIF only");
      return;
    }
    attachFile(file, file.name || "dropped image");
  });

  // --------------------------------------------------------------- voice
  // Haru-4B is a full-duplex speech model. Rust owns the server process and
  // the signalling proxy; the page owns the microphone and the peer
  // connection, so audio goes straight between WebView2 and Haru.
  const voice = {
    server: "offline",
    ready: false,
    external: false,
    busy: false,
    live: false,
    session: "",
    pc: null,
    stream: null,
    channel: null,
    audio: null,
    text: "",
    error: "",
    muted: false,
    speaking: false,
    latency: 0,
    waiter: null,
    poll: 0,
    port: 8998,
    model: "",
    reference: "",
    hangingUp: false,
  };

  const VOICE_RAMP = " .:-=+*#%@";

  function baseName(path) {
    if (!path) return "";
    const parts = String(path).split(/[\\/]/).filter(Boolean);
    return parts.length ? parts[parts.length - 1] : String(path);
  }

  function renderVoice() {
    const badge = $("#voice-state");
    if (!badge) return;
    const state = voice.live
      ? "live"
      : voice.server === "loading"
        ? "loading model"
        : voice.server;
    badge.textContent = state;
    badge.className = "voice-badge" + (
      voice.server === "error" ? " is-error" : voice.live ? " is-live" : voice.ready ? " is-ready" : ""
    );

    $("#voice-server").textContent = `:${voice.port}${voice.external ? " (external)" : ""}`;
    const model = baseName(voice.model);
    $("#voice-model").textContent = model || "not found";
    $("#voice-model").title = voice.model;
    const ref = baseName(voice.reference);
    $("#voice-ref").textContent = ref || "no reference";
    $("#voice-ref").title = voice.reference;
    $("#voice-session").textContent = voice.live ? "live" : voice.busy ? "connecting" : voice.session ? "waiting" : "off";

    const talk = $("#voice-talk");
    talk.disabled = voice.busy || (!voice.ready && !voice.live);
    talk.textContent = voice.live ? "Hang up" : voice.busy ? "..." : "Talk";
    talk.classList.toggle("is-live", voice.live);

    const mute = $("#voice-mute");
    mute.disabled = !voice.live;
    mute.classList.toggle("is-on", voice.muted);
    mute.textContent = voice.muted ? "unmute" : "mute";

    const heard = $("#voice-heard");
    heard.textContent = voice.live
      ? voice.muted ? "microphone muted" : voice.speaking ? "Haru speaking" : "listening"
      : voice.ready ? "ready to talk" : "listening is off";
    $("#voice-latency").textContent = voice.live && voice.latency ? `${Math.round(voice.latency)} ms` : "";

    let hint;
    if (!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia)) hint = "Microphone access is unavailable in this window.";
    else if (voice.error) hint = voice.error;
    else if (voice.server === "loading" || voice.server === "starting") hint = "Haru is loading the model. This takes a moment.";
    else if (voice.ready && voice.external && !voice.live) hint = "This Haru server was started outside Portside; stop it there.";
    else if (voice.ready && !voice.live) hint = "Press Talk and speak. Wired headphones keep the echo down.";
    else if (voice.live) hint = "Speak naturally. Haru listens while she talks.";
    else hint = "Start the voice server, then press Talk.";
    $("#voice-hint").textContent = hint;
  }

  function applyVoiceServer(s) {
    if (!s) return;
    voice.port = Number(s.port) || voice.port;
    voice.ready = !!s.ready;
    voice.external = !!s.external;
    voice.error = s.error || "";
    if (s.model) {
      voice.model = String(s.model);
      const field = document.querySelector('[data-field="voice_model"]');
      if (field && !field.value) field.value = voice.model;
    }
    if (s.reference) {
      voice.reference = String(s.reference);
      const field = document.querySelector('[data-field="voice_ref"]');
      if (field && !field.value) field.value = voice.reference;
    }
    if (s.ready) voice.server = "ready";
    else if (s.running || s.starting || s.external) voice.server = "loading";
    else if (s.error) voice.server = "error";
    else if (voice.server !== "starting") voice.server = "offline";
    renderVoice();
  }

  async function refreshVoice() {
    try {
      applyVoiceServer(await ipc("voice_status"));
    } catch (e) {
      voice.server = "error";
      voice.error = e.message || String(e);
      renderVoice();
    }
  }

  function startVoicePoll() {
    if (voice.poll) clearInterval(voice.poll);
    voice.poll = setInterval(async () => {
      if (voice.server !== "starting" && voice.server !== "loading") {
        clearInterval(voice.poll);
        voice.poll = 0;
        return;
      }
      try {
        applyVoiceServer(await ipc("voice_status"));
        if (voice.ready || voice.server === "error") {
          clearInterval(voice.poll);
          voice.poll = 0;
        }
      } catch (e) {
        clearInterval(voice.poll);
        voice.poll = 0;
        voice.server = "error";
        voice.error = e.message || String(e);
        renderVoice();
      }
    }, 1500);
  }

  async function voiceStart() {
    voice.error = "";
    voice.server = "starting";
    renderVoice();
    try {
      applyVoiceServer(await ipc("voice_start"));
      startVoicePoll();
    } catch (e) {
      voice.server = "error";
      voice.error = e.message || String(e);
      renderVoice();
    }
  }

  async function voiceStop() {
    if (voice.live || voice.busy) voiceHangup();
    try {
      await ipc("voice_stop");
    } catch (e) {
      voice.error = e.message || String(e);
    }
    voice.server = "offline";
    voice.ready = false;
    voice.external = false;
    renderVoice();
    refreshVoice();
  }

  function voiceWait(kind, timeoutMs = 180000) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (voice.waiter && voice.waiter.kind === kind) {
          voice.waiter = null;
          reject(new Error("the voice server did not answer"));
        }
      }, timeoutMs);
      voice.waiter = {
        kind,
        resolve: (value) => { clearTimeout(timer); resolve(value); },
        reject: (error) => { clearTimeout(timer); reject(error); },
      };
    });
  }

  function voiceFail(message) {
    voice.error = message;
    voice.busy = false;
    if (voice.waiter) {
      const waiter = voice.waiter;
      voice.waiter = null;
      waiter.reject(new Error(message));
    }
    voiceHangup();
  }

  function onVoice(d) {
    if (!d) return;
    if (d.kind === "error") {
      voiceFail(d.message || "voice error");
      return;
    }
    if (voice.waiter && voice.waiter.kind === d.kind) {
      const waiter = voice.waiter;
      voice.waiter = null;
      waiter.resolve(d);
    }
  }

  function appendVoiceText(text) {
    if (!text) return;
    voice.text = (voice.text + text).slice(-4000);
    const el = $("#voice-text");
    el.textContent = voice.text;
    el.scrollTop = el.scrollHeight;
  }

  function waitIce(pc, ms) {
    return new Promise((resolve) => {
      if (pc.iceGatheringState === "complete") return resolve();
      const done = () => {
        if (pc.iceGatheringState === "complete") {
          pc.removeEventListener("icegatheringstatechange", done);
          resolve();
        }
      };
      pc.addEventListener("icegatheringstatechange", done);
      setTimeout(() => {
        pc.removeEventListener("icegatheringstatechange", done);
        resolve();
      }, ms);
    });
  }

  async function voiceTalk() {
    if (voice.live) {
      voiceHangup();
      return;
    }
    if (!voice.ready || voice.busy) return;
    voice.error = "";
    voice.busy = true;
    voice.muted = false;
    voice.speaking = false;
    voice.latency = 0;
    voice.text = "";
    $("#voice-text").textContent = "";
    renderVoice();

    try {
      if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
        throw new Error("microphone access is unavailable in this window");
      }
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          channelCount: 1,
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
        },
      });
      voice.stream = stream;

      const sessionWaiter = voiceWait("session");
      await ipc("voice_begin");
      const session = await sessionWaiter;
      if (!session.session_id) throw new Error("the voice server returned no session");
      voice.session = session.session_id;

      const pc = new RTCPeerConnection({ iceServers: session.ice_servers || [] });
      voice.pc = pc;
      pc.addTrack(stream.getAudioTracks()[0], stream);

      pc.ontrack = (event) => {
        if (voice.pc !== pc) return;
        // The media element is the playback path. WebAudio is deliberately
        // not involved: closing its graph while a remote track was live hung
        // the WebView2 renderer. The waveform is drawn from voice.speaking.
        const stream = event.streams[0] || new MediaStream([event.track]);
        const audio = $("#haru-audio");
        if (!audio) return;
        audio.srcObject = stream;
        audio.volume = 1;
        voice.audio = audio;
        audio.onplaying = () => {
          voice.speaking = true;
          renderVoice();
        };
        audio.onpause = () => {
          voice.speaking = false;
          renderVoice();
        };
        audio.onended = () => {
          voice.speaking = false;
          renderVoice();
        };
        audio.play().catch((error) => {
          voice.error = `audio playback was blocked: ${error.message || error}`;
          renderVoice();
        });
      };

      pc.onconnectionstatechange = () => {
        if (voice.pc !== pc || voice.hangingUp) return;
        if (pc.connectionState === "failed" || pc.connectionState === "closed") {
          voiceFail("voice connection lost");
        }
      };

      const channel = pc.createDataChannel("events", { negotiated: true, id: 4 });
      voice.channel = channel;
      channel.onmessage = (event) => {
        if (voice.pc !== pc) return;
        let message;
        try { message = JSON.parse(event.data); } catch { return; }
        if (message.type === "session.ready") {
          voice.live = true;
          voice.busy = false;
          voice.error = "";
          renderVoice();
        } else if (message.type === "text") {
          appendVoiceText(message.text);
        } else if (message.type === "latency") {
          voice.latency = Number(message.lag_ms) || 0;
          renderVoice();
        } else if (message.type === "error") {
          voiceFail(message.message || "voice error");
        } else if (message.type === "session.done") {
          voiceHangup();
        }
      };
      channel.onclose = () => {
        if (voice.pc !== pc) return;
        if (voice.live && !voice.hangingUp) voiceFail("voice connection closed");
      };

      const offer = await pc.createOffer();
      await pc.setLocalDescription(offer);
      await waitIce(pc, 2500);

      const answerWaiter = voiceWait("answer");
      await ipc("voice_offer", {
        session_id: voice.session,
        sdp: pc.localDescription.sdp,
        type: pc.localDescription.type,
      });
      const answer = await answerWaiter;
      await pc.setRemoteDescription(answer.answer);
    } catch (e) {
      voiceFail(e.message || String(e));
    }
  }

  function voiceHangup() {
    if (voice.hangingUp) return;
    voice.hangingUp = true;
    const session = voice.session;
    voice.live = false;
    voice.busy = false;
    voice.session = "";
    voice.latency = 0;
    voice.speaking = false;
    if (voice.waiter) {
      const waiter = voice.waiter;
      voice.waiter = null;
      waiter.reject(new Error("voice session ended"));
    }
    // Stop the audio element before tearing down the peer connection: closing
    // a PC under a live media element is the other WebView2 freeze path.
    if (voice.audio) {
      try { voice.audio.pause(); } catch {}
      voice.audio.srcObject = null;
      voice.audio = null;
    }
    if (voice.stream) {
      voice.stream.getTracks().forEach((track) => track.stop());
      voice.stream = null;
    }
    if (voice.channel) {
      try { voice.channel.send(JSON.stringify({ type: "session.end" })); } catch {}
      try { voice.channel.close(); } catch {}
      voice.channel = null;
    }
    if (voice.pc) {
      const pc = voice.pc;
      voice.pc = null;
      setTimeout(() => { try { pc.close(); } catch {} }, 0);
    }
    voice.muted = false;
    if (session) ipc("voice_cancel", { session_id: session }).catch(() => {});
    renderVoice();
    setTimeout(() => { voice.hangingUp = false; }, 0);
  }

  function toggleVoiceMute() {
    if (!voice.stream) return;
    voice.muted = !voice.muted;
    voice.stream.getAudioTracks().forEach((track) => { track.enabled = !voice.muted; });
    renderVoice();
  }

  function drawVoiceWave() {
    const el = $("#voice-wave");
    if (!el) return;
    const page = document.querySelector('.page[data-page="voice"]');
    if (page && page.hidden) return;

    const cols = 96;
    const rows = 10;
    const grid = Array.from({ length: rows }, () => Array(cols).fill(" "));
    const now = Date.now() / 1000;
    const speaking = voice.speaking;
    for (let x = 0; x < cols; x++) {
      let level;
      if (speaking) {
        const envelope = 0.36 + 0.28 * Math.sin(x * 0.27 + now * 8.5) * Math.sin(x * 0.11 - now * 3.7);
        const pulse = Math.abs(Math.sin(x * 0.08 + now * 2.1));
        level = Math.max(0.06, Math.min(0.92, envelope * (0.55 + 0.45 * pulse)));
      } else {
        const envelope = 0.10 + 0.05 * Math.sin(x * 0.18 + now * 1.1);
        const pulse = Math.max(0, Math.sin(x * 0.11 - now * 1.7));
        level = envelope + 0.16 * pulse * pulse;
      }
      const half = Math.max(0, Math.min(rows / 2, level * (rows / 2)));
      for (let y = 0; y < rows; y++) {
        const d = Math.abs(y - (rows - 1) / 2);
        if (d <= half) {
          const t = 1 - d / Math.max(0.01, half);
          grid[y][x] = VOICE_RAMP[Math.max(1, Math.min(VOICE_RAMP.length - 1, Math.round(t * (VOICE_RAMP.length - 1))))];
        }
      }
    }
    el.textContent = grid.map((row) => row.join("")).join("\n");
  }

  for (const id of ["voice-start", "voice-stop", "voice-talk", "voice-mute"]) {
    const el = $(`#${id}`);
    if (!el) continue;
    el.addEventListener("click", () => {
      if (id === "voice-start") voiceStart();
      else if (id === "voice-stop") voiceStop();
      else if (id === "voice-talk") voiceTalk();
      else toggleVoiceMute();
    });
  }

  $("#voice-ref-pick").addEventListener("click", () => $("#voice-ref-file").click());
  $("#voice-ref-file").addEventListener("change", async () => {
    const file = $("#voice-ref-file").files[0];
    if (!file) return;
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      let binary = "";
      const step = 0x8000;
      for (let i = 0; i < bytes.length; i += step) {
        binary += String.fromCharCode(...bytes.subarray(i, i + step));
      }
      const data = btoa(binary);
      const saved = await ipc("voice_set_reference", { name: file.name, data });
      state.settings.voice_ref = saved.path;
      voice.reference = saved.path;
      fillSettings(state.settings);
      renderVoice();
    } catch (e) {
      voice.error = e.message || String(e);
      renderVoice();
    } finally {
      $("#voice-ref-file").value = "";
    }
  });
  // Small read-only hooks for the voice smoke test: they report whether the
  // remote track is reaching the media element and advancing.
  window.__psVoiceDebug = () => ({
    audio: voice.audio
      ? {
          paused: voice.audio.paused,
          time: Number(voice.audio.currentTime.toFixed(2)),
          ready: voice.audio.readyState,
          hasStream: !!voice.audio.srcObject,
        }
      : null,
    pc: voice.pc ? voice.pc.connectionState : null,
    ice: voice.pc ? voice.pc.iceConnectionState : null,
    receivers: voice.pc
      ? voice.pc.getReceivers().map((receiver) => ({
          kind: receiver.track.kind,
          state: receiver.track.readyState,
          muted: receiver.track.muted,
          enabled: receiver.track.enabled,
        }))
      : [],
    live: voice.live,
    busy: voice.busy,
  });

  window.__psVoiceStats = async () => {
    if (!voice.pc) return null;
    const report = await voice.pc.getStats();
    const out = {};
    report.forEach((stat) => {
      if (stat.type === "inbound-rtp" && stat.kind === "audio") {
        out.in = {
          bytes: stat.bytesReceived,
          samples: stat.totalSamplesReceived,
          packets: stat.packetsReceived,
          lost: stat.packetsLost,
          concealed: stat.concealedSamples,
          level: stat.audioLevel,
        };
      }
      if (stat.type === "outbound-rtp" && stat.kind === "audio") {
        out.out = { bytes: stat.bytesSent, packets: stat.packetsSent };
      }
    });
    return out;
  };

  setInterval(drawVoiceWave, 80);

  // --------------------------------------------------------------- events
  function ensureThought(el, label = "Thinking...") {
    let box = el.querySelector('.reasoning[data-current="1"]');
    if (box) return box;
    const chip = document.createElement("button");
    chip.className = "thought";
    const caret = document.createElement("span");
    caret.className = "caret";
    caret.textContent = ">";
    chip.append(caret, document.createTextNode(` ${label}`));
    box = document.createElement("div");
    box.className = "reasoning";
    box.dataset.current = "1";
    box.hidden = true;
    el.append(chip, box);
    chip.addEventListener("click", () => {
      box.hidden = !box.hidden;
      caret.textContent = box.hidden ? ">" : "v";
    });
    return box;
  }

  const events = {
    delta(d) {
      if (!state.firstToken) {
        state.firstToken = true;
        paintClock();
      }

      const entry = state.entries[d.idx];
      if (!entry) return;

      if (d.fresh) {
        entry.text = "";
        entry.reasoning = "";
        entry.thought = "";
        entry.stats = "";
        entry.working = false;
        entry.tools = [];
      }

      if (!d.reasoning && state.generating && repetitionDetected(d.text)) {
        stopForRepetition();
      }

      // Create or reset the bubble in every visible transcript before the
      // delta is appended, so the team view streams exactly like the chat.
      for (const root of transcriptRoots()) {
        root.querySelectorAll(".team-chat-empty").forEach((el) => el.remove());
        let el = findBubble(root, d.idx);
        if (!el || d.fresh) {
          const next = bubbleEl(entry, d.idx);
          if (el) el.replaceWith(next);
          else root.append(next);
          el = next;
        }
      }

      if (d.reasoning) entry.reasoning += d.text;
      else entry.text += d.text;

      for (const root of transcriptRoots()) {
        const el = findBubble(root, d.idx);
        if (!el) continue;
        if (d.reasoning) {
          ensureThought(el).textContent += d.text;
        } else {
          let body = el.querySelector(".body");
          if (!body) {
            body = document.createElement("div");
            body.className = "body";
            const stats = el.querySelector(".stats");
            el.insertBefore(body, stats || null);
          }
          body.textContent += d.text;
        }
        scrollRoot(root, false);
      }
    },

    // A tool round ended. Keep its text, thought and cards visible and add a
    // working line; the first delta of the next round replaces the text.
    reset(d) {
      const entry = state.entries[d.idx];
      if (!entry) return;
      entry.working = true;
      entry.stats = "";
      eachBubble(d.idx, (el) => el.replaceWith(bubbleEl(entry, d.idx)));
      if (state.teamChat) renderTeamChat();
      scrollBottom(false);
    },

    roundend(d) {
      if (!d || !d.entry) return;
      state.entries[d.idx] = d.entry;
      eachBubble(d.idx, (el) => el.replaceWith(bubbleEl(d.entry, d.idx)));
      if (state.teamChat) renderTeamChat();
      scrollBottom(false);
    },

    replace(d) {
      const entry = state.entries[d.idx];
      if (!entry) return;
      entry.text = d.text;
      entry.reasoning = d.reasoning;
      entry.working = false;
      if (!entry.thought && d.reasoning) entry.thought = "Thinking...";
      eachBubble(d.idx, (el) => el.replaceWith(bubbleEl(entry, d.idx)));
      if (state.teamChat) renderTeamChat();
      scrollBottom(false);
    },

    append(d) {
      state.entries.push(d.entry);
      transcript.append(bubbleEl(d.entry, d.idx));
      if (state.teamChat) renderTeamChat();
      scrollBottom(false);
    },

    status(d) {
      const text = (d && d.status) || "";
      if (/^compacting/i.test(text)) setCompaction(true, d.detail || "");
      else if (/^compacted|^compact failed|^nothing to compact/i.test(text)) setCompaction(false);
      setStatus(d.status, d.detail);
    },

    team(d) {
      if (!d || !d.run_id) return;
      refreshTeamRun();
      if (d.status === "done") {
        setStatus("team done", d.detail || "");
        showToast("team done", "ok", 6000);
      } else if (d.status === "blocked" || d.status === "failed") {
        setStatus(`team ${d.status}`, d.detail || "");
        showToast(`team ${d.status}`, "error", 8000);
      }
    },

    drag(d) {
      setDragging(d.on);
    },

    pending(d) {
      setPending(d.pending);
    },

    browser(d) {
      if (!d) return;
      if (d.open) openPanel("browser");
      if (typeof d.url === "string") $("#browser-url").value = d.url;
      if (d.network) $("#network-list").textContent = d.network;
      if (d.tabs) renderBrowserTabs(d.tabs);
      if (d.comment_ref !== undefined) {
        browserComment?.classList.remove("is-on");
        openComment(d.comment_ref, d.comment_name);
      }
      if (d.comments) renderComments(d.comments);
      if (typeof d.handoff === "boolean") applyHandoff(d.handoff, d.handoff_reason);
      if (typeof d.downloads === "boolean") {
        state.downloads = d.downloads;
        browserDownloads?.classList.toggle("is-on", state.downloads);
      }
      const parts = [];
      if (d.title) parts.push(d.title);
      if (d.url) parts.push(d.url);
      if (d.error) parts.push(d.error);
      browserStatus(parts.join("  ·  ") || "browser ready");
      if (!sidePanel.hidden && state.panelTab === "browser") browserBounds();
    },

    done(d) {
      setGenerating(false);
      state.chatId = d.chat_id || state.chatId;
      renderTranscript(d.entries);
      setSession(d.session);
      setMeter(d.meter);
      setChats(d.chats);
      setStatus(d.status, d.detail);
      scrollBottom(true);
    },

    failed(d) {
      setGenerating(false);
      renderTranscript(d.entries);
      setStatus(d.status, d.detail);
    },

    server: onServer,

    model(d) {
      if (!d) return;
      if (d.name) setModelName(d.name);
      if (d.port) {
        setStatus(
          `using :${d.port}`,
          d.edge0 ? "Edge0 is planning the team" : "Tiel is working the team"
        );
      }
    },
    voice: onVoice,
    hf: onHf,
    approval: onApproval,
    approval_closed: onApprovalClosed,
    compaction: onCompaction,
    compacted: onCompacted,
    compaction_audit: onCompactionAudit,
    tool: onTool,
    meter: setMeter,
    session: setSession,
    chats: setChats,
    models: setModels,
  };

  // --------------------------------------------------------------- boot
  function applyBoot(d) {
    state.chatId = d.chat_id || "";
    state.customCommands = Array.isArray(d.commands) ? d.commands : [];
    state.customAgents = Array.isArray(d.agents) ? d.agents : [];
    state.currentAgent = d.current_agent || "build";
    state.web = !!d.web;
    state.mcp = !!(d.permissions && d.permissions.mcp === "allow");
    state.code = !!(d.settings && d.settings.code);
    state.plan = !!d.plan && state.code;
    state.think = !!(d.settings && d.settings.code_think);
    state.workspace = d.workspace || (d.settings && d.settings.workspace) || "";
    state.project = d.project || "";
    state.projectName = d.project_name || "";
    state.modelName = d.model_name || "no model";
    fillSettings(d.settings);
    applyRea(d.rea);
    setModel(d.sel_model, d.model_name);
    setProjects(d.projects, d.project);
    setChats(d.chats);
    const projectPath = $("#project-path");
    if (projectPath) projectPath.value = state.workspace;
    setModels(d.models);
    refreshHfStatus();
    setSession(d.session);
    setMeter(d.meter);
    setLastCompaction(d.last_compaction);
    onServer(d.server);
    if (d.compacting || (d.server && d.server.compacting)) setCompaction(true, "");
    setPending(d.pending);
    setGenerating(false);
    $("#web").classList.toggle("is-on", state.web);
    $("#mcp").classList.toggle("is-on", state.mcp);
    $("#mcp").title = state.mcp
      ? "MCP enabled by this project; click to refresh the server count"
      : "offer the configured MCP servers' tools in this session";
    $("#code").classList.toggle("is-on", state.code);
    state.workspaceLoaded = false;
    window.__ps.codeWorkspaceReset?.();
    if (state.code) loadWorkspaceFiles();
    renderTranscript(d.entries);
    renderTeamChat();
    renderTeamChrome();
    renderAgentPicker();
    updateHint();
    const initial = location.hash.replace(/^#/, "");
    activate(state.teamChat ? "team" : labels[initial] ? initial : "chat");
    if (d.resume_mission) {
      window.setTimeout(() => sendPrompt(d.resume_mission), 600);
    }
  }

  function start() {
    if (!window.ipc) {
      setTimeout(start, 50);
      return;
    }
    ipc("boot")
      .then((d) => {
        applyBoot(d);
        refreshVoice();
        refreshTeamRun();
      })
      .catch(showError);
  }

  // F5 reloads from disk in debug builds, so a CSS/JS edit is F5, not a build.
  addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !$("#agent-menu").hidden) {
      closeAgentMenu();
      return;
    }
    if (e.key === "Escape" && !$("#workspace-modal").hidden) {
      closeWorkspaceModal();
      return;
    }
    if (e.key === "Escape" && !$("#move-chat").hidden) {
      closeMoveChat();
      return;
    }
    if (e.key === "F5") {
      e.preventDefault();
      location.reload();
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "b" || e.key === "B")) {
      e.preventDefault();
      openPanel("browser");
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "f" || e.key === "F")) {
      e.preventDefault();
      openPanel("files");
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "n" || e.key === "N")) {
      e.preventDefault();
      openPanel("network");
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "a" || e.key === "A")) {
      e.preventDefault();
      openPanel("agents");
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "m" || e.key === "M")) {
      e.preventDefault();
      openPanel("mobile");
      return;
    }
    if (e.ctrlKey && e.altKey && (e.key === "p" || e.key === "P")) {
      e.preventDefault();
      openPanel("processes");
      return;
    }
    if (e.ctrlKey && !e.altKey && (e.key === "k" || e.key === "K")) {
      e.preventDefault();
      openPalette();
      return;
    }
    if (e.ctrlKey && !e.altKey && (e.key === "n" || e.key === "N")) {
      e.preventDefault();
      newChat();
      return;
    }
    if (e.ctrlKey && !e.altKey && (e.key === "l" || e.key === "L")) {
      e.preventDefault();
      activate("chat");
      $("#draft").focus();
      return;
    }
    if (e.key === "Escape" && !$("#palette").hidden) {
      closePalette();
      return;
    }
    if (e.key === "Escape" && !$("#toast").hidden) {
      hideToast();
      return;
    }
    if (e.key === "Escape" && sidePanel && !sidePanel.hidden) {
      closePanel();
      return;
    }
    if (!e.ctrlKey) return;
    if (e.key === "1") activate("chat");
    else if (e.key === "2") activate("voice");
    else if (e.key === "3") activate("models");
    else if (e.key === "4") activate("settings");
  });

  // The file viewer lives in code.js; expose only the host pieces it needs.
  window.__ps.ui = {
    ipc,
    state,
    $,
    $$,
    activate,
    showError,
    copyText,
    refreshSend,
    updateHint,
    loadWorkspaceFiles,
    fmtBytes,
    pickProject,
    setStatus,
  };

  start();
})();
