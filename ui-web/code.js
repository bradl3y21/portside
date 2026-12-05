// Portside code viewer: workspace tree, file tabs, syntax highlighting, find
// and quick open. Read-only by design, like the OpenCode file pane it follows.
(() => {
  "use strict";

  const host = window.__ps.ui;
  if (!host) return;
  const { ipc, state, $, activate, showError, copyText, refreshSend, updateHint, fmtBytes } = host;

  // ---------------------------------------------------------------- state
  state.codeTabs = Array.isArray(state.codeTabs) ? state.codeTabs : [];
  state.codeActive = typeof state.codeActive === "string" ? state.codeActive : "";
  state.codeContent = state.codeContent || null;
  state.codeWrap = !!state.codeWrap;
  state.codeExpanded = state.codeExpanded && typeof state.codeExpanded === "object" ? state.codeExpanded : {};
  state.codeFilter = state.codeFilter || "";
  state.codeFind = state.codeFind || { query: "", ranges: [], index: 0 };
  state.codeQuickMatches = state.codeQuickMatches || [];
  state.codeQuickIndex = state.codeQuickIndex || 0;
  state.codeSideWidth = state.codeSideWidth || 252;
  state.codeWorkspaceKey = state.codeWorkspaceKey || "";
  state.codeFilesLoaded = false;
  state.codePrefsReady = false;
  state.codeEditing = false;
  state.codeEditDirty = false;
  state.codeEditBase = "";
  state.codeStale = false;
  state.codeChanges = {};
  state.codeGit = false;
  state.codeGitError = "";
  state.codeChangesOnly = false;
  state.codeDiffMode = false;
  state.codeDiff = null;

  const CODE_WRAP_KEY = "portside.code.wrap";
  const CODE_SIDE_KEY = "portside.code.sideWidth";
  const CODE_FIND = "portside-find";
  const CODE_FIND_CURRENT = "portside-find-current";
  const hasHighlights = !!(window.CSS && CSS.highlights && typeof Highlight === "function");

  let codeLoadingPath = "";
  let codeFilesPromise = null;
  let codeWatchTimer = 0;
  let codeWatchPath = "";
  let codeWatchStat = "";
  let codeTreeRows = [];
  let codeQuickRows = [];
  let codeSideDragging = false;

  // ---------------------------------------------------------------- dom
  const codePage = $('.page[data-page="code"]');
  const codeSideEl = $("#code-side");
  const codeTreeEl = $("#code-tree");
  const codeFilterEl = $("#code-filter");
  const codeCountEl = $("#code-count");
  const codeTabbarEl = $("#code-tabbar");
  const codeTabsEl = $("#code-tabs");
  const codeToolbarEl = $("#code-toolbar");
  const codePathEl = $("#code-path");
  const codeViewEl = $("#code-view");
  const codeEmptyEl = $("#code-empty");
  const codeContentEl = $("#code-content");
  const codeStatusEl = $("#code-status");
  const codeFindEl = $("#code-find");
  const codeFindInput = $("#code-find-input");
  const codeFindCount = $("#code-find-count");
  const codeQuickEl = $("#code-quick");
  const codeQuickInput = $("#code-quick-input");
  const codeQuickList = $("#code-quick-list");
  const codeQuickCount = $("#code-quick-count");
  const codeEditBtn = $("#code-edit");
  const codeSaveBtn = $("#code-save");
  const codeCancelBtn = $("#code-cancel");
  const codeChangesBtn = $("#code-changes");
  const codeDiffBtn = $("#code-diff");
  const codeFileBtn = $("#code-file");
  const codeDiffEl = $("#code-diff-view");

  if (!codePage || !codeTreeEl || !codeContentEl) return;

  let codeEditEl = null;
  let codeEditPre = null;
  let codeEditInput = null;
  let codeEditFrame = 0;
  let codeChangesPromise = null;

  // ---------------------------------------------------------------- helpers
  function codePageVisible() {
    return !!(codePage && !codePage.hidden);
  }

  function codeKey() {
    let root = String(state.workspace || state.project || "default")
      .replace(/\\/g, "/")
      .replace(/^\/\/\?\//, "");
    if (/^UNC\//i.test(root)) root = "//" + root.slice(4);
    root = root.replace(/\/+$/, "").toLowerCase();
    return "portside.code." + root;
  }

  function codePrefsWrite() {
    if (!state.codePrefsReady) return;
    try {
      localStorage.setItem(
        codeKey(),
        JSON.stringify({
          tabs: state.codeTabs.map((tab) => ({ path: tab.path, pinned: !!tab.pinned })),
          active: state.codeActive,
          expanded: state.codeExpanded,
          changesOnly: !!state.codeChangesOnly,
        }),
      );
    } catch {}
  }

  function codeRestorePrefs() {
    if (state.codePrefsReady) return;
    state.codeTabs = [];
    state.codeActive = "";
    state.codeExpanded = {};
    state.codeChangesOnly = false;
    state.codePrefsReady = true;
    try {
      const rawRoot = String(state.workspace || state.project || "default");
      const legacyKeys = [
        "portside.code." + rawRoot,
        "portside.code." + rawRoot.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase(),
      ];
      const raw =
        localStorage.getItem(codeKey()) ||
        legacyKeys.map((key) => localStorage.getItem(key)).find(Boolean);
      const data = raw ? JSON.parse(raw) : null;
      if (!data) return;
      if (Array.isArray(data.tabs)) {
        const seen = new Set();
        for (const item of data.tabs) {
          const path = typeof item === "string" ? item : item && item.path;
          if (!path || seen.has(path)) continue;
          seen.add(path);
          state.codeTabs.push({ path, pinned: !!(item && item.pinned), scrollTop: 0 });
        }
      }
      if (typeof data.active === "string" && state.codeTabs.some((tab) => tab.path === data.active)) {
        state.codeActive = data.active;
      } else if (state.codeTabs.length) {
        state.codeActive = state.codeTabs[0].path;
      }
      if (data.expanded && typeof data.expanded === "object") state.codeExpanded = { ...data.expanded };
      state.codeChangesOnly = !!data.changesOnly;
    } catch {}
  }

  function codePruneTabs() {
    if (state.workspaceTruncated) return;
    const files = state.workspaceFiles || [];
    if (!files.length) return;
    const set = new Set(files);
    for (const path of Object.keys(state.codeChanges || {})) set.add(path);
    const before = state.codeTabs.length;
    state.codeTabs = state.codeTabs.filter((tab) => set.has(tab.path));
    if (!state.codeTabs.some((tab) => tab.path === state.codeActive)) {
      state.codeActive = state.codeTabs[0] ? state.codeTabs[0].path : "";
    }
    if (state.codeEditing && !state.codeTabs.some((tab) => tab.path === state.codeActive)) {
      codeExitEdit();
    }
    if (state.codeTabs.length !== before) codePrefsWrite();
  }

  function codeNotice(text, bad) {
    const div = document.createElement("div");
    div.className = "code-notice" + (bad ? " is-bad" : "");
    div.textContent = text;
    return div;
  }

  function codeStatus(data) {
    if (state.codeDiffMode) return codeStatusDiff();
    if (!codeStatusEl) return;
    codeStatusEl.replaceChildren();
    const add = (text, cls) => {
      if (text === undefined || text === null || text === "") return;
      const span = document.createElement("span");
      span.textContent = text;
      if (cls) span.className = cls;
      codeStatusEl.append(span);
    };
    if (!data) return;
    if (data.error) {
      add("read failed", "is-bad");
      add(data.error);
      return;
    }
    add(data.path || state.codeActive);
    if (data.image) {
      add("IMAGE");
      if (data.size) add(fmtBytes(data.size));
      const imageOwner = codeOwnerFor(data.path || state.codeActive);
      if (imageOwner) add(imageOwner.running ? `${imageOwner.id} writing` : imageOwner.id, "is-owner");
      add("read-only");
      codeToolbarEditState();
      return;
    }
    add(codeLanguage(data.path || state.codeActive).toUpperCase());
    if (data.total_lines) add(`${data.total_lines} lines`);
    if (data.bytes) add(fmtBytes(data.bytes));
    if (data.hash) add(`sha ${data.hash.slice(0, 8)}`);
    if (data.truncated) add("truncated", "is-warn");
    const change = codeChangeFor(data.path || state.codeActive);
    if (change) add(`changed ${change.status === "U" ? "untracked" : change.status}`, "is-warn");
    const owner = codeOwnerFor(data.path || state.codeActive);
    if (owner) add(owner.running ? `${owner.id} writing` : owner.id, "is-owner");
    add("read-only");
    codeToolbarEditState();
  }

  function codeCanEdit() {
    const data = state.codeContent;
    return !!(
      data &&
      !data.error &&
      !data.image &&
      !data.truncated &&
      typeof data.content === "string"
    );
  }

  function codeToolbarEditState() {
    const change = state.codeChanges[state.codeActive];
    if (codeDiffBtn) {
      codeDiffBtn.hidden = state.codeDiffMode || !change;
      codeDiffBtn.disabled = !change;
    }
    if (codeFileBtn) codeFileBtn.hidden = !state.codeDiffMode;
    if (state.codeDiffMode) {
      if (codeEditBtn) codeEditBtn.hidden = true;
      if (codeSaveBtn) codeSaveBtn.hidden = true;
      if (codeCancelBtn) codeCancelBtn.hidden = true;
      const diffReload = $("#code-reload");
      if (diffReload) diffReload.hidden = true;
      return;
    }
    if (codeEditBtn) {
      codeEditBtn.hidden = state.codeEditing;
      codeEditBtn.disabled = !state.codeEditing && !codeCanEdit();
      codeEditBtn.title = codeCanEdit()
        ? "Edit this file"
        : "This file is too large or not editable";
    }
    if (codeSaveBtn) codeSaveBtn.hidden = !state.codeEditing;
    if (codeCancelBtn) codeCancelBtn.hidden = !state.codeEditing;
    const reload = $("#code-reload");
    if (reload) {
      reload.disabled = state.codeEditing;
      reload.hidden = false;
    }
  }

  function codeStatusMessage(text, cls) {
    if (!codeStatusEl) return;
    codeStatusEl.replaceChildren();
    const span = document.createElement("span");
    span.textContent = text;
    if (cls) span.className = cls;
    codeStatusEl.append(span);
    if (state.codeEditing) {
      const hint = document.createElement("span");
      hint.textContent = "Ctrl+S save \u00b7 Esc cancel";
      codeStatusEl.append(hint);
    }
  }

  function codeStatusEdit() {
    if (!codeStatusEl) return;
    codeStatusEl.replaceChildren();
    const add = (text, cls) => {
      if (text === undefined || text === null || text === "") return;
      const span = document.createElement("span");
      span.textContent = text;
      if (cls) span.className = cls;
      codeStatusEl.append(span);
    };
    const data = state.codeContent || {};
    add(data.path || state.codeActive);
    add(String(data.language || codeLanguage(state.codeActive)).toUpperCase());
    add(`${splitCodeLines(codeEditInput ? codeEditInput.value : "").length} lines`);
    add(state.codeEditDirty ? "modified" : "editing", state.codeEditDirty ? "is-warn" : "");
    if (state.codeStale) add("changed on disk", "is-warn");
    const owner = codeOwnerFor(data.path || state.codeActive);
    if (owner) add(owner.running ? `${owner.id} writing` : owner.id, "is-owner");
    add("Ctrl+S save");
    add("Esc cancel");
    codeToolbarEditState();
  }

  function showCodeEmpty(message) {
    if (state.codeEditing) codeExitEdit();
    state.codeDiffMode = false;
    state.codeDiff = null;
    if (codeDiffEl) {
      codeDiffEl.hidden = true;
      codeDiffEl.replaceChildren();
    }
    state.codeContent = null;
    clearInterval(codeWatchTimer);
    codeWatchTimer = 0;
    codeWatchPath = "";
    if (codeContentEl) {
      codeContentEl.hidden = true;
      codeContentEl.replaceChildren();
    }
    if (codeEmptyEl) {
      codeEmptyEl.hidden = false;
      const text = codeEmptyEl.querySelector(".code-empty-text");
      if (text) {
        text.textContent =
          message ||
          "Pick a file from the tree, or press Ctrl+P to search the workspace.";
      }
    }
    if (codeToolbarEl) codeToolbarEl.hidden = true;
    if (codePathEl) codePathEl.textContent = "";
    if (codeStatusEl) codeStatusEl.replaceChildren();
    codeFindClose();
    renderCodeTabs();
  }

  function codeLanguage(path) {
    const name = String(path || "").split("/").pop().toLowerCase();
    if (name === "dockerfile") return "docker";
    if (name === "makefile" || name === "cmakelists.txt") return "make";
    const ext = name.includes(".") ? name.split(".").pop() : "";
    const map = {
      rs: "rust",
      js: "js",
      mjs: "js",
      cjs: "js",
      jsx: "js",
      ts: "ts",
      tsx: "ts",
      mts: "ts",
      cts: "ts",
      py: "python",
      pyw: "python",
      json: "json",
      jsonc: "jsonc",
      html: "html",
      htm: "html",
      vue: "html",
      svelte: "html",
      xml: "html",
      svg: "html",
      css: "css",
      scss: "css",
      less: "css",
      md: "md",
      markdown: "md",
      sh: "shell",
      bash: "shell",
      zsh: "shell",
      ps1: "shell",
      bat: "shell",
      cmd: "shell",
      toml: "toml",
      ini: "toml",
      cfg: "toml",
      yml: "yaml",
      yaml: "yaml",
      c: "c",
      h: "c",
      cc: "cpp",
      cpp: "cpp",
      cxx: "cpp",
      hpp: "cpp",
      hh: "cpp",
      go: "go",
      java: "java",
      kt: "kotlin",
      kts: "kotlin",
      sql: "sql",
    };
    return map[ext] || "text";
  }

  function codeIcon(name) {
    const lower = String(name || "").toLowerCase();
    const ext = lower.includes(".") ? lower.split(".").pop() : "";
    const map = {
      rs: "rs",
      js: "js",
      mjs: "js",
      cjs: "js",
      jsx: "jsx",
      ts: "ts",
      tsx: "tsx",
      py: "py",
      json: "json",
      jsonc: "json",
      html: "html",
      htm: "html",
      css: "css",
      scss: "scss",
      md: "md",
      markdown: "md",
      toml: "toml",
      yml: "yml",
      yaml: "yml",
      sh: "sh",
      bash: "sh",
      ps1: "ps1",
      bat: "bat",
      c: "c",
      h: "h",
      cpp: "cpp",
      cc: "cpp",
      hpp: "hpp",
      go: "go",
      java: "java",
      kt: "kt",
      kts: "kt",
      sql: "sql",
      png: "png",
      jpg: "jpg",
      jpeg: "jpg",
      gif: "gif",
      webp: "webp",
      svg: "svg",
      ico: "ico",
    };
    if (map[ext]) return { label: map[ext], ext };
    if (lower === "dockerfile") return { label: "dock", ext: "docker" };
    if (lower === "makefile") return { label: "make", ext: "make" };
    if (ext) return { label: ext.slice(0, 3), ext };
    return { label: "\u00b7", ext: "" };
  }

  function codeScore(query, path) {
    const hay = String(path || "").toLowerCase();
    const needle = String(query || "").toLowerCase();
    if (!needle) return 1;
    if (hay.includes(needle)) {
      return (hay.endsWith(needle) ? 200 : 120) - hay.length * 0.01;
    }
    let at = 0;
    let streak = 0;
    let score = 0;
    for (let i = 0; i < hay.length && at < needle.length; i++) {
      if (hay[i] === needle[at]) {
        at++;
        streak++;
        score += streak;
      } else {
        streak = 0;
      }
    }
    return at === needle.length ? score : 0;
  }

  function codeChangeFor(path) {
    return state.codeChanges[path] || null;
  }

  function codeChangeClass(change) {
    if (!change) return "";
    if (change.status === "A") return "is-add";
    if (change.status === "D") return "is-del";
    if (change.status === "R") return "is-rename";
    if (change.status === "U") return "is-untracked";
    return "is-mod";
  }

  function codeChangeLabel(change) {
    if (!change) return "";
    if (change.status === "U") return "?";
    return change.status;
  }

  function codeOwners() {
    const run = state.teamRun;
    if (!run || !Array.isArray(run.tasks)) return {};
    const normalize = (root) =>
      String(root || "")
        .replace(/\\/g, "/")
        .replace(/^\/\/\?\//, "")
        .replace(/\/+$/, "")
        .toLowerCase();
    if (run.workspace && state.workspace && normalize(run.workspace) !== normalize(state.workspace)) {
      return {};
    }
    const owners = {};
    for (const task of run.tasks) {
      if (!task || !Array.isArray(task.files)) continue;
      const running = task.status === "running";
      for (const file of task.files) {
        const path = String(file).replace(/\\/g, "/").replace(/^\.\//, "");
        const previous = owners[path];
        if (!previous || running) {
          owners[path] = {
            id: task.id,
            title: task.title,
            agent: task.agent || task.owner || "",
            running,
          };
        }
      }
    }
    return owners;
  }

  function codeOwnerFor(path) {
    return codeOwners()[path] || null;
  }

  function codeUpdateChangesButton() {
    if (!codeChangesBtn) return;
    const count = Object.keys(state.codeChanges).length;
    codeChangesBtn.textContent = count ? `changes ${count}` : "changes";
    codeChangesBtn.classList.toggle("is-on", !!state.codeChangesOnly);
    codeChangesBtn.disabled = !state.codeGit;
    codeChangesBtn.title = state.codeGit
      ? "Show changed files only"
      : state.codeGitError || "not a git repository";
  }

  function codeLoadChanges() {
    if (codeChangesPromise) return codeChangesPromise;
    codeChangesPromise = ipc("workspace_status")
      .then((data) => {
        state.codeChanges = {};
        for (const change of data.changes || []) {
          if (change && change.path) state.codeChanges[change.path] = change;
        }
        state.codeGit = !!data.git;
        state.codeGitError = data.error || "";
      })
      .catch((error) => {
        state.codeChanges = {};
        state.codeGit = false;
        state.codeGitError = error.message || String(error);
      })
      .finally(() => {
        codeChangesPromise = null;
        codeUpdateChangesButton();
        renderCodeTree();
        if (state.codeActive && !state.codeEditing && !state.codeDiffMode) {
          codeStatus(state.codeContent);
        }
      });
    return codeChangesPromise;
  }

  // ---------------------------------------------------------------- tree
  function codeBuildTree(files) {
    const root = { dirs: new Map(), files: [] };
    for (const path of files) {
      const parts = String(path).split("/").filter(Boolean);
      let node = root;
      for (let i = 0; i < parts.length - 1; i++) {
        const name = parts[i];
        let child = node.dirs.get(name);
        if (!child) {
          child = { dirs: new Map(), files: [] };
          node.dirs.set(name, child);
        }
        node = child;
      }
      if (parts.length) node.files.push(parts[parts.length - 1]);
    }
    return root;
  }

  function codeDirRow(name, path, depth, expanded) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "code-tree-row";
    row.style.paddingLeft = `${8 + depth * 12}px`;
    row.title = path;
    row.setAttribute("role", "treeitem");
    row.setAttribute("aria-expanded", expanded ? "true" : "false");
    const twisty = document.createElement("span");
    twisty.className = "twisty";
    twisty.textContent = expanded ? "v" : ">";
    const label = document.createElement("span");
    label.className = "tree-name";
    label.textContent = name;
    row.append(twisty, label);
    row.addEventListener("click", () => {
      state.codeExpanded[path] = !expanded;
      codePrefsWrite();
      renderCodeTree();
    });
    return row;
  }

  function codeFileRow(path, depth, showDir) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "code-tree-row" + (path === state.codeActive ? " is-active" : "");
    row.dataset.path = path;
    row.setAttribute("role", "treeitem");
    row.setAttribute("aria-selected", path === state.codeActive ? "true" : "false");
    row.style.paddingLeft = `${8 + depth * 12 + (showDir ? 0 : 12)}px`;
    row.title = path;
    const info = codeIcon(path.split("/").pop());
    const icon = document.createElement("span");
    icon.className = "code-icon";
    icon.dataset.ext = info.ext;
    icon.textContent = info.label;
    const name = document.createElement("span");
    name.className = "tree-name";
    name.textContent = path.split("/").pop();
    row.append(icon, name);
    const change = codeChangeFor(path);
    const owner = codeOwnerFor(path);
    if (change || owner || showDir) {
      const tail = document.createElement("span");
      tail.className = "tree-tail";
      if (change) {
        const badge = document.createElement("span");
        badge.className = "code-change " + codeChangeClass(change);
        badge.textContent = codeChangeLabel(change);
        badge.title = `${change.path}: ${change.status === "U" ? "untracked" : change.status}`;
        tail.append(badge);
      }
      if (owner) {
        const badge = document.createElement("span");
        badge.className = "code-owner" + (owner.running ? " is-running" : "");
        badge.textContent = owner.id;
        badge.title = `${owner.id} \u00b7 ${owner.agent} \u00b7 ${owner.title}`;
        tail.append(badge);
      }
      if (showDir) {
        const dir = document.createElement("span");
        dir.className = "tree-dir";
        dir.textContent = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
        tail.append(dir);
      }
      row.append(tail);
    }
    row.addEventListener("click", () => {
      if (change && change.status === "D") openCodeDiff(path);
      else openCodeFile(path);
    });
    row.addEventListener("dblclick", () => {
      if (change && change.status === "D") openCodeDiff(path);
      else openCodeFile(path, { pin: true });
    });
    codeTreeRows.push(row);
    return row;
  }

  function renderCodeDir(node, prefix, depth) {
    const dirs = [...node.dirs.entries()].sort((a, b) => a[0].localeCompare(b[0]));
    const files = [...node.files].sort((a, b) => a.localeCompare(b));
    for (const [name, child] of dirs) {
      const path = prefix ? `${prefix}/${name}` : name;
      if (state.codeExpanded[path] === undefined) state.codeExpanded[path] = depth === 0;
      const expanded = !!state.codeExpanded[path];
      codeTreeEl.append(codeDirRow(name, path, depth, expanded));
      if (expanded) renderCodeDir(child, path, depth + 1);
    }
    for (const name of files) {
      const path = prefix ? `${prefix}/${name}` : name;
      codeTreeEl.append(codeFileRow(path, depth, false));
    }
  }

  function renderCodeTree(error) {
    if (!codeTreeEl) return;
    const top = codeTreeEl.scrollTop;
    codeTreeEl.replaceChildren();
    codeTreeRows = [];
    codeUpdateChangesButton();
    if (codeCountEl) codeCountEl.textContent = "";
    if (!state.workspace) {
      if (codeCountEl) codeCountEl.textContent = "no workspace";
      codeTreeEl.append(codeNotice("Choose a project from the sidebar to browse its files."));
      return;
    }
    if (error || state.workspaceError) {
      if (codeCountEl) codeCountEl.textContent = "unavailable";
      codeTreeEl.append(codeNotice("Workspace unavailable: " + (error || "could not list files"), true));
      return;
    }
    if (!state.codeFilesLoaded) {
      if (codeCountEl) codeCountEl.textContent = "loading\u2026";
      return;
    }
    const listed = new Set(state.workspaceFiles || []);
    for (const path of Object.keys(state.codeChanges || {})) listed.add(path);
    const files = state.codeChangesOnly
      ? [...listed].filter((path) => !!state.codeChanges[path])
      : [...listed];
    if (codeCountEl) {
      const changed = Object.keys(state.codeChanges || {}).length;
      codeCountEl.textContent = `${files.length}${state.workspaceTruncated ? "+" : ""} file${files.length === 1 ? "" : "s"}${changed ? ` \u00b7 ${changed} changed` : ""}`;
    }
    if (!files.length) {
      codeTreeEl.append(
        codeNotice(
          state.codeChangesOnly && !state.codeGit
            ? "This workspace is not a git repository."
            : state.codeChangesOnly
              ? "No changed files."
              : "This project folder has no files to show.",
        ),
      );
      return;
    }
    const query = (state.codeFilter || "").trim();
    if (query) {
      const matches = files
        .map((path) => ({ path, score: codeScore(query, path) }))
        .filter((item) => item.score > 0)
        .sort((a, b) => b.score - a.score || a.path.length - b.path.length)
        .slice(0, 200);
      if (!matches.length) {
        codeTreeEl.append(codeNotice("No matching files."));
        return;
      }
      for (const match of matches) codeTreeEl.append(codeFileRow(match.path, 0, true));
      codeTreeEl.scrollTop = 0;
      return;
    }
    renderCodeDir(codeBuildTree(files), "", 0);
    codeTreeEl.scrollTop = top;
  }

  // ---------------------------------------------------------------- tabs
  function renderCodeTabs() {
    if (!codeTabbarEl || !codeTabsEl) return;
    codeTabsEl.replaceChildren();
    for (const tab of state.codeTabs) {
      const row = document.createElement("div");
      row.className =
        "code-tab" +
        (tab.path === state.codeActive ? " is-active" : "") +
        (tab.pinned ? "" : " is-preview");
      row.dataset.path = tab.path;
      row.title = tab.path;
      row.setAttribute("role", "tab");
      row.setAttribute("aria-selected", tab.path === state.codeActive ? "true" : "false");
      const name = document.createElement("span");
      name.className = "code-tab-name";
      name.textContent =
        tab.path.split("/").pop() +
        (state.codeEditing && tab.path === state.codeActive && state.codeEditDirty ? " *" : "");
      const close = document.createElement("button");
      close.type = "button";
      close.className = "code-tab-close";
      close.textContent = "x";
      close.title = "Close";
      close.setAttribute("aria-label", `Close ${tab.path}`);
      close.addEventListener("click", (event) => {
        event.stopPropagation();
        closeCodeTab(tab.path);
      });
      row.append(name, close);
      row.addEventListener("click", () => openCodeFile(tab.path));
      row.addEventListener("auxclick", (event) => {
        if (event.button === 1) {
          event.preventDefault();
          closeCodeTab(tab.path);
        }
      });
      codeTabsEl.append(row);
    }
    requestAnimationFrame(() => {
      const active = codeTabsEl.querySelector(".code-tab.is-active");
      if (active) active.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
  }

  function saveCodeScroll() {
    if (!codeViewEl || !state.codeActive) return;
    const tab = state.codeTabs.find((item) => item.path === state.codeActive);
    if (tab) tab.scrollTop = codeViewEl.scrollTop;
  }

  function openCodeFile(path, opts = {}) {
    if (!path) return;
    if (!state.workspace) {
      const tries = opts._tries || 0;
      if (tries < 20) {
        setTimeout(() => openCodeFile(path, { ...opts, _tries: tries + 1 }), 250);
      } else {
        activate("code");
        showCodeEmpty("Choose a project from the sidebar to browse its files.");
      }
      return;
    }
    if (state.codeDiffMode) {
      codeExitDiff();
      if (path === state.codeActive) return;
    }
    if (state.codeEditing) {
      if (path === state.codeActive) {
        if (opts.pin) {
          const tab = state.codeTabs.find((item) => item.path === path);
          if (tab) tab.pinned = true;
          codePrefsWrite();
          renderCodeTabs();
        }
        codeEditInput?.focus();
        return;
      }
      if (state.codeEditDirty && !confirm("Discard unsaved changes?")) return;
      codeExitEdit();
    }
    if (!state.codePrefsReady) codeRestorePrefs();
    if (codePageVisible() && state.codeContent && state.codeContent.path === state.codeActive) {
      saveCodeScroll();
    }
    activate("code");
    const existing = state.codeTabs.find((tab) => tab.path === path);
    if (existing) {
      if (opts.pin) existing.pinned = true;
      state.codeActive = path;
    } else if (!opts.pin) {
      const preview = state.codeTabs.find((tab) => !tab.pinned);
      if (preview) {
        preview.path = path;
        preview.scrollTop = 0;
        state.codeActive = path;
        codePrefsWrite();
        renderCodeTabs();
        renderCodeTree();
        loadCodeFile(path, { force: true });
        return;
      }
      state.codeTabs.push({ path, pinned: false, scrollTop: 0 });
      state.codeActive = path;
    } else {
      state.codeTabs.push({ path, pinned: true, scrollTop: 0 });
      state.codeActive = path;
    }
    codePrefsWrite();
    renderCodeTabs();
    renderCodeTree();
    loadCodeFile(path, { keepScroll: true });
  }

  function closeCodeTab(path) {
    const at = state.codeTabs.findIndex((tab) => tab.path === path);
    if (at < 0) return;
    if (state.codeDiffMode && path === state.codeActive) {
      state.codeDiffMode = false;
      state.codeDiff = null;
      if (codeDiffEl) {
        codeDiffEl.hidden = true;
        codeDiffEl.replaceChildren();
      }
      if (codeContentEl) codeContentEl.hidden = false;
    }
    if (state.codeEditing && path === state.codeActive) {
      if (state.codeEditDirty && !confirm("Discard unsaved changes?")) return;
      codeExitEdit();
    }
    if (!state.codeEditing && codePageVisible() && state.codeContent && state.codeContent.path === state.codeActive) {
      saveCodeScroll();
    }
    state.codeTabs.splice(at, 1);
    if (state.codeActive === path) {
      const next = state.codeTabs[Math.min(at, state.codeTabs.length - 1)];
      state.codeActive = next ? next.path : "";
    }
    codePrefsWrite();
    renderCodeTabs();
    renderCodeTree();
    if (state.codeActive) loadCodeFile(state.codeActive, { keepScroll: true });
    else showCodeEmpty();
  }

  // ---------------------------------------------------------------- loading
  function isCodeImage(path) {
    return /\.(png|jpe?g|gif|webp|bmp|ico|svg|avif)$/i.test(String(path || ""));
  }

  function splitCodeLines(text, keepTrailing = false) {
    const lines = String(text === undefined || text === null ? "" : text).split("\n");
    if (!keepTrailing && lines.length && lines[lines.length - 1] === "") lines.pop();
    return lines.length ? lines : [""];
  }

  function loadCodeFile(path, opts = {}) {
    if (!path) {
      showCodeEmpty();
      return;
    }
    if (state.codeDiffMode) {
      if (path === state.codeActive) return;
      codeExitDiff();
    }
    if (state.codeEditing) {
      if (path === state.codeActive) return;
      codeExitEdit();
    }
    if (!opts.force && codeLoadingPath === path) return;
    codeLoadingPath = path;
    const tab = state.codeTabs.find((item) => item.path === path);
    if (
      opts.keepScroll &&
      tab &&
      codeViewEl &&
      state.codeContent &&
      state.codeContent.path === path
    ) {
      tab.scrollTop = codeViewEl.scrollTop;
    }
    state.codeActive = path;
    if (codePathEl) {
      codePathEl.textContent = path;
      codePathEl.title = path;
    }
    if (codeToolbarEl) codeToolbarEl.hidden = false;
    if (codeEmptyEl) codeEmptyEl.hidden = true;
    if (codeContentEl) codeContentEl.hidden = false;
    codeFindClose();
    if (isCodeImage(path)) {
      loadCodeImage(path);
      return;
    }
    if (codeContentEl) codeContentEl.replaceChildren(codeNotice("loading\u2026"));
    ipc("workspace_read", { path, limit: 240_000 })
      .then((data) => {
        if (state.codeActive !== path) return;
        if (codeLoadingPath === path) codeLoadingPath = "";
        state.codeContent = data;
        state.codeContent.path = data.path || path;
        state.codeContent.language = codeLanguage(state.codeContent.path);
        renderCodeView();
        codeStatus(state.codeContent);
        const current = state.codeTabs.find((item) => item.path === path);
        if (current && typeof current.scrollTop === "number" && codeViewEl) {
          requestAnimationFrame(() => {
            if (state.codeActive === path) codeViewEl.scrollTop = current.scrollTop;
          });
        }
        codeStartWatch(path);
      })
      .catch((error) => {
        if (state.codeActive !== path) return;
        if (codeLoadingPath === path) codeLoadingPath = "";
        state.codeContent = { path, error: error.message };
        if (codeContentEl) codeContentEl.replaceChildren(codeNotice("read failed: " + error.message, true));
        codeStatus(state.codeContent);
        codeStartWatch(path);
      });
  }

  function loadCodeImage(path) {
    if (codeContentEl) codeContentEl.replaceChildren(codeNotice("loading image\u2026"));
    ipc("workspace_asset", { path })
      .then((data) => {
        if (state.codeActive !== path) return;
        if (codeLoadingPath === path) codeLoadingPath = "";
        state.codeContent = { path, image: true, size: data.size, mime: data.mime };
        const box = document.createElement("div");
        box.className = "code-image";
        const image = document.createElement("img");
        image.alt = path;
        image.src = `data:${data.mime};base64,${data.b64}`;
        box.append(image);
        if (codeContentEl) codeContentEl.replaceChildren(box);
        codeStatus(state.codeContent);
        codeStartWatch(path);
      })
      .catch((error) => {
        if (state.codeActive !== path) return;
        if (codeLoadingPath === path) codeLoadingPath = "";
        state.codeContent = { path, error: error.message };
        if (codeContentEl) codeContentEl.replaceChildren(codeNotice("preview failed: " + error.message, true));
        codeStatus(state.codeContent);
        codeStartWatch(path);
      });
  }

  function renderCodeLinesHtml(text, language, keepTrailing = false) {
    const lines = splitCodeLines(text, keepTrailing);
    const lexer = codeLexer(language || "text");
    let lexState = lexer.start ? lexer.start() : null;
    const out = [];
    for (let i = 0; i < lines.length; i++) {
      const step = lexer.line(lines[i], lexState);
      lexState = step.state;
      out.push(
        `<div class="code-line" data-line="${i + 1}"><span class="ln">${i + 1}</span><span class="lc">${step.html || " "}</span></div>`,
      );
    }
    return out.join("");
  }

  function renderCodeView() {
    const data = state.codeContent;
    if (!data || data.error || data.image || !codeContentEl) return;
    const box = document.createElement("div");
    box.className = "code-lines";
    box.innerHTML = renderCodeLinesHtml(data.content, data.language);
    codeContentEl.replaceChildren(box);
    codeContentEl.classList.toggle("is-wrap", state.codeWrap);
    codeToolbarEditState();
  }

  function renderCodeEditHighlight() {
    if (!codeEditPre || !codeEditInput) return;
    const box = document.createElement("div");
    box.className = "code-lines";
    box.innerHTML = renderCodeLinesHtml(codeEditInput.value, state.codeContent.language, true);
    codeEditPre.replaceChildren(box);
    syncCodeEditScroll();
  }

  function syncCodeEditScroll() {
    if (!codeEditInput || !codeEditPre) return;
    codeEditPre.scrollTop = codeEditInput.scrollTop;
    codeEditPre.scrollLeft = codeEditInput.scrollLeft;
  }

  function onCodeEditInput() {
    if (!codeEditInput) return;
    const dirty = codeEditInput.value !== state.codeEditBase;
    if (dirty !== state.codeEditDirty) {
      state.codeEditDirty = dirty;
      codeStatusEdit();
      renderCodeTabs();
    }
    if (codeEditFrame) cancelAnimationFrame(codeEditFrame);
    codeEditFrame = requestAnimationFrame(() => {
      codeEditFrame = 0;
      renderCodeEditHighlight();
    });
  }

  function onCodeEditKeyDown(event) {
    if (!codeEditInput) return;
    if (event.key === "Tab") {
      event.preventDefault();
      const start = codeEditInput.selectionStart;
      const end = codeEditInput.selectionEnd;
      let inserted = false;
      try {
        inserted = document.execCommand("insertText", false, "  ");
      } catch {}
      if (!inserted) {
        codeEditInput.setRangeText("  ", start, end, "end");
        onCodeEditInput();
      }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "s") {
      event.preventDefault();
      codeSave();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      codeCancelEdit();
    }
  }

  function codeEnterEdit() {
    if (state.codeEditing || !codeCanEdit() || !codeContentEl) return;
    const data = state.codeContent;
    const top = codeViewEl.scrollTop;
    state.codeEditing = true;
    state.codeEditBase = data.content;
    state.codeEditDirty = false;
    state.codeStale = false;
    clearInterval(codeWatchTimer);
    codeWatchTimer = 0;
    codeFindClose();
    codeContentEl.hidden = true;
    codeViewEl.classList.add("is-editing");
    const box = document.createElement("div");
    box.className = "code-edit" + (state.codeWrap ? " is-wrap" : "");
    const pre = document.createElement("pre");
    pre.className = "code-edit-highlight";
    pre.setAttribute("aria-hidden", "true");
    const input = document.createElement("textarea");
    input.className = "code-edit-input";
    input.spellcheck = false;
    input.autocomplete = "off";
    input.autocapitalize = "off";
    input.wrap = state.codeWrap ? "soft" : "off";
    input.value = data.content;
    input.setAttribute("aria-label", `Edit ${data.path || state.codeActive}`);
    box.append(pre, input);
    codeViewEl.append(box);
    codeEditEl = box;
    codeEditPre = pre;
    codeEditInput = input;
    renderCodeEditHighlight();
    input.addEventListener("input", onCodeEditInput);
    input.addEventListener("scroll", syncCodeEditScroll);
    input.addEventListener("keydown", onCodeEditKeyDown);
    input.focus();
    input.setSelectionRange(0, 0);
    input.scrollTop = top;
    syncCodeEditScroll();
    codeToolbarEditState();
    codeStatusEdit();
    renderCodeTabs();
  }

  function codeExitEdit() {
    if (!state.codeEditing) return;
    state.codeEditing = false;
    state.codeEditDirty = false;
    state.codeEditBase = "";
    if (codeEditFrame) {
      cancelAnimationFrame(codeEditFrame);
      codeEditFrame = 0;
    }
    if (codeEditEl) {
      codeEditEl.remove();
      codeEditEl = null;
      codeEditPre = null;
      codeEditInput = null;
    }
    codeViewEl.classList.remove("is-editing");
    if (codeContentEl) codeContentEl.hidden = false;
    codeToolbarEditState();
    renderCodeTabs();
  }

  function codeCancelEdit() {
    if (!state.codeEditing) return;
    if (state.codeEditDirty && !confirm("Discard unsaved changes?")) return;
    const top = codeEditInput ? codeEditInput.scrollTop : 0;
    codeExitEdit();
    renderCodeView();
    codeStatus(state.codeContent);
    if (state.codeActive) codeStartWatch(state.codeActive);
    requestAnimationFrame(() => {
      if (codeViewEl) codeViewEl.scrollTop = top;
    });
  }

  async function codeSave(force = false) {
    if (!state.codeEditing || !codeEditInput || !state.codeContent) return;
    const path = state.codeContent.path || state.codeActive;
    const content = codeEditInput.value;
    const base = state.codeContent.hash || "";
    const top = codeEditInput.scrollTop;
    codeStatusMessage("saving\u2026");
    try {
      const data = await ipc("workspace_write", {
        path,
        content,
        base_hash: base,
        force,
      });
      state.codeContent = {
        ...state.codeContent,
        path: data.path || path,
        content: content.replace(/\r\n/g, "\n"),
        hash: data.hash,
        bytes: data.bytes,
        crlf: !!data.crlf,
        total_lines: splitCodeLines(content).length,
        truncated: false,
        language: codeLanguage(data.path || path),
      };
      state.codeEditBase = state.codeContent.content;
      state.codeEditDirty = false;
      state.codeStale = false;
      codeExitEdit();
      renderCodeView();
      codeStatus(state.codeContent);
      codeStartWatch(state.codeContent.path);
      codeLoadFiles(true);
      requestAnimationFrame(() => {
        if (codeViewEl) codeViewEl.scrollTop = top;
      });
    } catch (error) {
      const message = (error && error.message) || String(error);
      if (message.startsWith("conflict:") && !force) {
        if (confirm("This file changed on disk while you were editing.\n\nOverwrite it with your version?")) {
          return codeSave(true);
        }
        codeStatusMessage("save cancelled: file changed on disk", "is-warn");
        return;
      }
      codeStatusMessage("save failed: " + message.replace(/^conflict:\s*/, ""), "is-bad");
    }
  }

  function diffRow(kind, oldNo, newNo, text) {
    const row = document.createElement("div");
    row.className = "diff-line " + kind;
    const old = document.createElement("span");
    old.className = "dl-old";
    old.textContent = oldNo === "" || oldNo === null ? "" : String(oldNo);
    const neu = document.createElement("span");
    neu.className = "dl-new";
    neu.textContent = newNo === "" || newNo === null ? "" : String(newNo);
    const code = document.createElement("span");
    code.className = "dl-text";
    code.textContent = text;
    row.append(old, neu, code);
    return row;
  }

  function diffCounts(text) {
    let add = 0;
    let del = 0;
    for (const line of String(text || "").split("\n")) {
      if (line.startsWith("+++") || line.startsWith("---")) continue;
      if (line.startsWith("+")) add++;
      else if (line.startsWith("-")) del++;
    }
    return { add, del };
  }

  function renderCodeDiff() {
    if (!codeDiffEl) return;
    const data = state.codeDiff;
    const text = data ? String(data.text || "") : "";
    if (data && data.binary) {
      codeDiffEl.replaceChildren(codeNotice("Binary file; no text diff."));
      return;
    }
    const lines = text.split("\n");
    if (lines.length && lines[lines.length - 1] === "") lines.pop();
    if (!lines.length) {
      codeDiffEl.replaceChildren(codeNotice("No changes."));
      return;
    }
    const box = document.createElement("div");
    box.className = "diff-lines";
    let oldLine = 0;
    let newLine = 0;
    for (const line of lines) {
      if (line.startsWith("@@")) {
        const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
        if (match) {
          oldLine = Number(match[1]);
          newLine = Number(match[2]);
        }
        box.append(diffRow("hunk", "", "", line));
        continue;
      }
      if (
        line.startsWith("diff --git") ||
        line.startsWith("index ") ||
        line.startsWith("new file mode") ||
        line.startsWith("deleted file mode") ||
        line.startsWith("similarity index") ||
        line.startsWith("rename from") ||
        line.startsWith("rename to") ||
        line.startsWith("+++") ||
        line.startsWith("---")
      ) {
        box.append(diffRow("meta", "", "", line));
        continue;
      }
      if (line.startsWith("+")) {
        box.append(diffRow("add", "", newLine, line));
        newLine++;
        continue;
      }
      if (line.startsWith("-")) {
        box.append(diffRow("rem", oldLine, "", line));
        oldLine++;
        continue;
      }
      if (line.startsWith(" ")) {
        box.append(diffRow("ctx", oldLine, newLine, line));
        oldLine++;
        newLine++;
        continue;
      }
      if (line.startsWith("\\")) {
        box.append(diffRow("meta", "", "", line));
        continue;
      }
      box.append(diffRow("meta", "", "", line));
    }
    codeDiffEl.replaceChildren(box);
  }

  function codeStatusDiff() {
    if (!codeStatusEl) return;
    const data = state.codeDiff;
    const counts = diffCounts(data ? data.text : "");
    const owner = data ? codeOwnerFor(data.path) : null;
    codeStatusEl.replaceChildren();
    const add = (text, cls) => {
      if (text === undefined || text === null || text === "") return;
      const span = document.createElement("span");
      span.textContent = text;
      if (cls) span.className = cls;
      codeStatusEl.append(span);
    };
    add(data ? data.path : state.codeActive);
    add("DIFF");
    add(`+${counts.add} -${counts.del}`);
    if (data && data.truncated) add("truncated", "is-warn");
    if (owner) add(owner.running ? `${owner.id} writing` : owner.id, "is-owner");
    add("read-only");
    codeToolbarEditState();
  }

  function codeEnterDiff(data) {
    if (!data || !codeDiffEl) return;
    if (state.codeEditing) {
      if (state.codeEditDirty && !confirm("Discard unsaved changes?")) return;
      codeExitEdit();
    }
    state.codeDiffMode = true;
    state.codeDiff = data;
    if (codeContentEl) codeContentEl.hidden = true;
    codeDiffEl.hidden = false;
    if (codeEmptyEl) codeEmptyEl.hidden = true;
    if (codePathEl) {
      codePathEl.textContent = `${data.path} (diff)`;
      codePathEl.title = data.path;
    }
    if (codeToolbarEl) codeToolbarEl.hidden = false;
    if (codeViewEl) {
      codeViewEl.scrollTop = 0;
      codeViewEl.scrollLeft = 0;
    }
    renderCodeDiff();
    codeStatusDiff();
    codeToolbarEditState();
  }

  function openCodeDiff(path) {
    if (!path) return;
    if (state.codeEditing) {
      if (state.codeEditDirty && !confirm("Discard unsaved changes?")) return;
      codeExitEdit();
    }
    if (!state.codeTabs.some((tab) => tab.path === path)) {
      state.codeTabs.push({ path, pinned: true, scrollTop: 0 });
    }
    state.codeActive = path;
    codePrefsWrite();
    renderCodeTabs();
    renderCodeTree();
    ipc("workspace_diff", { path })
      .then((data) => {
        if (state.codeActive !== path) return;
        codeEnterDiff({
          path: data.path || path,
          text: data.diff || "",
          binary: !!data.binary,
          truncated: !!data.truncated,
        });
      })
      .catch(showError);
  }

  function showCodeDiff(path, text) {
    if (!path || !text) return;
    activate("code");
    if (!state.codeTabs.some((tab) => tab.path === path)) {
      state.codeTabs.push({ path, pinned: true, scrollTop: 0 });
    }
    state.codeActive = path;
    codePrefsWrite();
    renderCodeTabs();
    renderCodeTree();
    codeEnterDiff({ path, text, binary: false, truncated: false });
  }

  function codeExitDiff() {
    if (!state.codeDiffMode) return;
    const path = state.codeDiff ? state.codeDiff.path : state.codeActive;
    state.codeDiffMode = false;
    state.codeDiff = null;
    if (codeDiffEl) {
      codeDiffEl.hidden = true;
      codeDiffEl.replaceChildren();
    }
    if (codeContentEl) codeContentEl.hidden = false;
    codeToolbarEditState();
    if (path) loadCodeFile(path, { keepScroll: true, force: true });
    else showCodeEmpty();
  }

  function codeStartWatch(path) {
    if (state.codeEditing) return;
    codeWatchPath = path;
    codeWatchStat = "";
    clearInterval(codeWatchTimer);
    codeWatchTimer = setInterval(() => {
      if (document.hidden || !codePageVisible() || state.codeActive !== codeWatchPath) return;
      ipc("workspace_stat", { path: codeWatchPath })
        .then((stat) => {
          const signature = `${stat.size}:${stat.modified_ms}`;
          if (codeWatchStat && codeWatchStat !== signature) {
            loadCodeFile(codeWatchPath, { keepScroll: true, force: true });
          }
          codeWatchStat = signature;
        })
        .catch(() => {});
    }, 2500);
  }

  function codeRefreshAfterWrite(path) {
    if (!path) return;
    if (state.codeEditing && state.codeActive === path) {
      state.codeStale = true;
      codeStatusEdit();
      codeLoadFiles(true);
      return;
    }
    codeLoadFiles(true).then(() => {
      if (state.codeActive === path) loadCodeFile(path, { keepScroll: true, force: true });
    });
  }

  // ---------------------------------------------------------------- find
  function codeFindOpen() {
    if (!codeFindEl || !codeFindInput) return;
    if (state.codeDiffMode) return;
    if (!state.codeContent || state.codeContent.error || state.codeContent.image) return;
    codeFindEl.hidden = false;
    codeFindInput.focus();
    codeFindInput.select();
    if (codeFindInput.value) codeFindRun();
  }

  function codeFindClose() {
    if (!codeFindEl) return;
    codeFindEl.hidden = true;
    state.codeFind = { query: "", ranges: [], index: 0 };
    if (codeFindInput) codeFindInput.value = "";
    if (codeFindCount) codeFindCount.textContent = "0/0";
    if (hasHighlights) {
      CSS.highlights.delete(CODE_FIND);
      CSS.highlights.delete(CODE_FIND_CURRENT);
    }
  }

  function codeFindRun() {
    if (!codeFindInput) return;
    const query = codeFindInput.value;
    state.codeFind.query = query;
    state.codeFind.index = 0;
    state.codeFind.ranges = [];
    if (!query || !codeContentEl) {
      codeFindPaint();
      return;
    }
    if (state.codeEditing && codeEditInput) {
      const hay = codeEditInput.value.toLowerCase();
      const needle = query.toLowerCase();
      for (let at = hay.indexOf(needle); at !== -1; at = hay.indexOf(needle, at + needle.length)) {
        state.codeFind.ranges.push({ start: at, end: at + needle.length });
        if (state.codeFind.ranges.length >= 5000) break;
      }
      codeFindPaint();
      return;
    }
    const root = codeContentEl.querySelector(".code-lines");
    if (!root) {
      codeFindPaint();
      return;
    }
    const needle = query.toLowerCase();
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const hay = node.data.toLowerCase();
      if (!hay.includes(needle)) continue;
      for (let at = hay.indexOf(needle); at !== -1; at = hay.indexOf(needle, at + needle.length)) {
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + needle.length);
        state.codeFind.ranges.push(range);
        if (state.codeFind.ranges.length >= 5000) break;
      }
      if (state.codeFind.ranges.length >= 5000) break;
    }
    codeFindPaint();
  }

  function codeFindPaint() {
    const ranges = state.codeFind.ranges;
    const index = state.codeFind.index;
    const active = ranges[index];
    if (state.codeEditing && codeEditInput) {
      const match = ranges[index];
      if (match) {
        codeEditInput.focus();
        codeEditInput.setSelectionRange(match.start, match.end);
        const line = codeEditInput.value.slice(0, match.start).split("\n").length - 1;
        const lineHeight = parseFloat(getComputedStyle(codeEditInput).lineHeight) || 19;
        const top = line * lineHeight;
        const viewTop = codeEditInput.scrollTop;
        const height = codeEditInput.clientHeight;
        if (top < viewTop || top + lineHeight > viewTop + height) {
          codeEditInput.scrollTop = Math.max(0, top - height / 2);
          syncCodeEditScroll();
        }
      }
      if (codeFindCount) {
        codeFindCount.textContent = ranges.length ? `${index + 1}/${ranges.length}` : "0/0";
      }
      return;
    }
    if (hasHighlights) {
      CSS.highlights.set(CODE_FIND, new Highlight(...ranges.filter((range) => range !== active)));
      if (active) CSS.highlights.set(CODE_FIND_CURRENT, new Highlight(active));
      else CSS.highlights.delete(CODE_FIND_CURRENT);
    }
    if (codeFindCount) {
      codeFindCount.textContent = ranges.length ? `${index + 1}/${ranges.length}` : "0/0";
    }
    if (active) {
      const element = active.startContainer.parentElement;
      if (element) element.scrollIntoView({ block: "center", inline: "nearest" });
    }
  }

  function codeFindNext(dir) {
    const count = state.codeFind.ranges.length;
    if (!count) return;
    state.codeFind.index = (state.codeFind.index + dir + count) % count;
    codeFindPaint();
  }

  // ---------------------------------------------------------------- quick open
  function codeQuickMatches(query) {
    const files = state.workspaceFiles || [];
    const needle = String(query || "").trim().toLowerCase();
    if (!needle) return files.slice(0, 80);
    return files
      .map((path) => ({ path, score: codeScore(needle, path) }))
      .filter((item) => item.score > 0)
      .sort((a, b) => b.score - a.score || a.path.length - b.path.length)
      .slice(0, 80)
      .map((item) => item.path);
  }

  function paintCodeQuickActive() {
    codeQuickRows.forEach((row, index) => row.classList.toggle("is-active", index === state.codeQuickIndex));
    const active = codeQuickRows[state.codeQuickIndex];
    if (active) active.scrollIntoView({ block: "nearest" });
  }

  function codeQuickRender() {
    if (!codeQuickList || !codeQuickInput) return;
    const matches = codeQuickMatches(codeQuickInput.value);
    state.codeQuickMatches = matches;
    if (state.codeQuickIndex >= matches.length) state.codeQuickIndex = Math.max(0, matches.length - 1);
    codeQuickList.replaceChildren();
    codeQuickRows = [];
    matches.forEach((path, index) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "code-quick-row" + (index === state.codeQuickIndex ? " is-active" : "");
      row.dataset.path = path;
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", index === state.codeQuickIndex ? "true" : "false");
      const name = document.createElement("span");
      name.className = "q-name";
      name.textContent = path.split("/").pop();
      const dir = document.createElement("span");
      dir.className = "q-dir";
      dir.textContent = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
      row.append(name, dir);
      row.addEventListener("click", () => {
        openCodeFile(path, { pin: true });
        codeQuickClose();
      });
      row.addEventListener("mousemove", () => {
        state.codeQuickIndex = index;
        paintCodeQuickActive();
      });
      codeQuickList.append(row);
      codeQuickRows.push(row);
    });
    if (codeQuickCount) {
      codeQuickCount.textContent = `${matches.length}${state.workspaceTruncated ? "+" : ""}`;
    }
    paintCodeQuickActive();
  }

  function codeQuickOpen() {
    if (!codeQuickEl || !codeQuickInput) return;
    activate("code");
    if (!state.codeFilesLoaded) codeLoadFiles().then(() => codeQuickRender());
    codeQuickEl.hidden = false;
    codeQuickInput.value = "";
    state.codeQuickIndex = 0;
    codeQuickRender();
    setTimeout(() => codeQuickInput.focus(), 0);
  }

  function codeQuickClose() {
    if (!codeQuickEl) return;
    codeQuickEl.hidden = true;
    if (codeQuickInput) codeQuickInput.value = "";
    state.codeQuickMatches = [];
    state.codeQuickIndex = 0;
  }

  // ---------------------------------------------------------------- workspace
  function codeLoadFiles(force = false) {
    if (codeFilesPromise) return codeFilesPromise;
    if (!force && state.codeFilesLoaded) return Promise.resolve();
    codeFilesPromise = ipc("workspace_files")
      .then((data) => {
        state.workspaceFiles = Array.isArray(data.files) ? data.files : [];
        state.workspaceTruncated = !!data.truncated;
        state.workspace = data.root || state.workspace;
        state.workspaceLoaded = true;
        state.workspaceError = false;
        state.codeFilesLoaded = true;
        codeWorkspaceChanged();
      })
      .catch((error) => {
        state.workspaceFiles = [];
        state.workspaceTruncated = false;
        state.workspaceLoaded = true;
        state.workspaceError = true;
        state.codeFilesLoaded = true;
        codeWorkspaceChanged(error.message);
      })
      .finally(() => {
        codeFilesPromise = null;
      });
    return codeFilesPromise;
  }

  function codeWorkspaceChanged(error) {
    const key = state.workspace || state.project || "";
    if (key !== state.codeWorkspaceKey) {
      state.codeWorkspaceKey = key;
      state.codeContent = null;
      state.codeChanges = {};
      codeLoadingPath = "";
      state.codePrefsReady = false;
      codeRestorePrefs();
    }
    codePruneTabs();
    renderCodeTree(error);
    renderCodeTabs();
    if (!state.codeActive) {
      showCodeEmpty(
        state.workspace ? undefined : "Choose a project from the sidebar to browse its files.",
      );
      return;
    }
    if (!state.codeContent || state.codeContent.path !== state.codeActive) {
      loadCodeFile(state.codeActive, { keepScroll: true });
    }
    codeLoadChanges();
  }

  function codeWorkspaceReset() {
    if (state.codeEditing) codeExitEdit();
    state.codeFilesLoaded = false;
    state.codeWorkspaceKey = "";
    state.codeContent = null;
    codeLoadingPath = "";
    state.codePrefsReady = false;
    state.codeChanges = {};
    state.codeDiffMode = false;
    state.codeDiff = null;
    if (codeDiffEl) {
      codeDiffEl.hidden = true;
      codeDiffEl.replaceChildren();
    }
    clearInterval(codeWatchTimer);
    codeWatchTimer = 0;
    if (codePageVisible()) codeActivate();
  }

  function codeTeamChanged() {
    if (!codePageVisible()) return;
    renderCodeTree();
    if (state.codeActive && !state.codeEditing && !state.codeDiffMode) {
      codeStatus(state.codeContent);
    }
  }

  function codeActivate() {
    if (!state.workspace) {
      renderCodeTree();
      showCodeEmpty("Choose a project from the sidebar to browse its files.");
      return;
    }
    const key = state.workspace || state.project || "";
    if (key && key !== state.codeWorkspaceKey) {
      state.codeWorkspaceKey = key;
      state.codePrefsReady = false;
      codeRestorePrefs();
    }
    if (!state.codeFilesLoaded) codeLoadFiles();
    else codeWorkspaceChanged();
    if (state.codeEditing) return;
    if (state.codeActive && state.codeContent && state.codeContent.path === state.codeActive) {
      loadCodeFile(state.codeActive, { keepScroll: true, force: true });
    } else if (state.codeActive) {
      loadCodeFile(state.codeActive, { keepScroll: true });
    }
  }

  function toolFilePath(tool) {
    if (!tool) return "";
    const args = typeof tool.args === "string" ? tool.args : "";
    let path = "";
    const match = /"path"\s*:\s*"((?:\\.|[^"\\])*)"/.exec(args);
    if (match) {
      try {
        path = JSON.parse(`"${match[1]}"`);
      } catch {
        path = match[1];
      }
    }
    if (!path) {
      const diff =
        /^\+\+\+\s+b\/(.+)$/m.exec(tool.result || "") ||
        /^---\s+a\/(.+)$/m.exec(tool.result || "");
      if (diff) path = diff[1].trim();
    }
    if (!path) return "";
    return path.replace(/\\/g, "/").replace(/^\.\//, "").trim();
  }

  // ---------------------------------------------------------------- highlight
  function esc(value) {
    return String(value).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  function words(value) {
    return new Set(String(value || "").split(/\s+/).filter(Boolean));
  }

  const LANG = {
    rust: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"'],
      keywords: words(
        "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while yield",
      ),
      types: words(
        "String Vec Option Result Box HashMap HashSet Arc Rc usize isize u8 u16 u32 u64 i8 i16 i32 i64 f32 f64 bool char str",
      ),
      bool: ["true", "false"],
    },
    js: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'", "`"],
      multiline: true,
      keywords: words(
        "as async await break case catch class const continue debugger default delete do else export extends false finally for from function get if import in instanceof let new null of return set static super switch this throw true try typeof undefined var void while with yield",
      ),
      types: words(
        "Object Array String Number Boolean Promise Map Set WeakMap WeakSet Date RegExp Error JSON Math console window document globalThis",
      ),
      bool: ["true", "false", "null", "undefined"],
    },
    ts: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'", "`"],
      multiline: true,
      keywords: words(
        "as async await break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in infer instanceof interface is keyof let namespace new null of private protected public readonly return satisfies set static super switch this throw true try type typeof undefined var void while with yield",
      ),
      types: words(
        "Object Array String Number Boolean Promise Map Set WeakMap WeakSet Date RegExp Error JSON Math console window document globalThis any unknown never void string number boolean bigint symbol",
      ),
      bool: ["true", "false", "null", "undefined"],
    },
    python: {
      line: "#",
      strings: ['"', "'"],
      triple: true,
      keywords: words(
        "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield match case",
      ),
      types: words("str int float bool list dict set tuple bytes object type"),
      bool: ["True", "False", "None"],
    },
    go: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "`"],
      multiline: true,
      keywords: words(
        "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
      ),
      types: words(
        "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any",
      ),
      bool: ["true", "false", "nil"],
    },
    c: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'"],
      keywords: words(
        "auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while",
      ),
      types: words("size_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t bool"),
      bool: ["true", "false", "NULL"],
    },
    cpp: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'"],
      keywords: words(
        "alignas alignof auto break case catch class const constexpr continue default delete do double else enum explicit export extern false float for friend goto if inline int long mutable namespace new noexcept nullptr operator override private protected public register return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while",
      ),
      types: words(
        "std string vector map set unique_ptr shared_ptr size_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t bool",
      ),
      bool: ["true", "false", "nullptr"],
    },
    java: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'"],
      keywords: words(
        "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while var record sealed permits",
      ),
      types: words("String Integer Long Double Float Boolean List Map Set Optional Object"),
      bool: ["true", "false", "null"],
    },
    kotlin: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"', "'"],
      multiline: true,
      keywords: words(
        "as break by catch class companion const constructor continue data do else enum false finally for fun if import in interface internal is lateinit object open operator override package private protected public return sealed super suspend this throw true try typealias val var when where while",
      ),
      types: words("String Int Long Double Float Boolean List Map Set MutableList MutableMap Unit Any"),
      bool: ["true", "false", "null"],
    },
    shell: {
      line: "#",
      strings: ['"', "'"],
      multiline: true,
      vars: true,
      keywords: words("if then else elif fi for while do done case esac function in select until time"),
      bool: ["true", "false"],
    },
    sql: {
      line: "--",
      block: ["/*", "*/"],
      strings: ["'"],
      keywords: words(
        "select from where insert into values update set delete create table alter drop join left right inner outer on group by order having limit offset union all distinct as and or not null is like in exists case when then else end primary key foreign references index view",
      ),
      bool: ["true", "false", "null"],
    },
    toml: {
      line: "#",
      strings: ['"', "'"],
      keywords: words("true false"),
      bool: ["true", "false"],
    },
    yaml: {
      line: "#",
      strings: ['"', "'"],
      keywords: words("true false null yes no on off"),
      bool: ["true", "false", "null"],
    },
    json: {
      strings: ['"'],
      json: true,
      bool: ["true", "false", "null"],
    },
    jsonc: {
      line: "//",
      block: ["/*", "*/"],
      strings: ['"'],
      json: true,
      bool: ["true", "false", "null"],
    },
    css: {
      block: ["/*", "*/"],
      strings: ['"', "'"],
      css: true,
      valueWords: words(
        "important inherit initial unset none auto block inline flex grid absolute relative fixed sticky var calc rgb rgba hsl hsla url linear-gradient repeat min max clamp",
      ),
    },
    docker: {
      line: "#",
      strings: ['"', "'"],
      keywords: words(
        "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL HEALTHCHECK SHELL",
      ),
    },
    make: {
      line: "#",
      strings: ['"', "'"],
      keywords: words("ifeq ifneq ifdef ifndef else endif include define endef export unexport override"),
    },
    text: {},
  };

  function genericLexer(lang) {
    const cfg = LANG[lang] || LANG.text;
    return {
      line(text, state) {
        state = state || { block: null, string: null, cssValue: false };
        let html = "";
        let i = 0;
        const emit = (cls, value) => {
          if (!value) return;
          html += cls ? `<span class="tok-${cls}">${esc(value)}</span>` : esc(value);
        };
        while (i < text.length) {
          if (state.block) {
            const end = text.indexOf(state.block, i);
            if (end < 0) {
              emit("com", text.slice(i));
              i = text.length;
              break;
            }
            emit("com", text.slice(i, end + state.block.length));
            i = end + state.block.length;
            state.block = null;
            continue;
          }
          if (state.string) {
            const quote = state.string;
            let j = i;
            let closed = false;
            while (j < text.length) {
              if (text[j] === "\\") {
                j += 2;
                continue;
              }
              if (text.startsWith(quote, j)) {
                j += quote.length;
                closed = true;
                break;
              }
              j++;
            }
            emit("str", text.slice(i, j));
            i = j;
            if (closed) state.string = null;
            continue;
          }
          const ch = text[i];
          if (cfg.line && text.startsWith(cfg.line, i)) {
            emit("com", text.slice(i));
            break;
          }
          if (cfg.block && text.startsWith(cfg.block[0], i)) {
            const end = text.indexOf(cfg.block[1], i + cfg.block[0].length);
            if (end < 0) {
              emit("com", text.slice(i));
              state.block = cfg.block[1];
              break;
            }
            emit("com", text.slice(i, end + cfg.block[1].length));
            i = end + cfg.block[1].length;
            continue;
          }
          if (cfg.triple && (text.startsWith('"""', i) || text.startsWith("'''", i))) {
            const quote = text.slice(i, i + 3);
            const end = text.indexOf(quote, i + 3);
            if (end < 0) {
              emit("str", text.slice(i));
              state.string = quote;
              break;
            }
            emit("str", text.slice(i, end + 3));
            i = end + 3;
            continue;
          }
          if (lang === "rust" && ch === "'") {
            const life = /^'[A-Za-z_][A-Za-z0-9_]*/.exec(text.slice(i));
            if (life && !text.slice(i + life[0].length).startsWith("'")) {
              emit("type", life[0]);
              i += life[0].length;
              continue;
            }
          }
          if (cfg.strings && cfg.strings.includes(ch)) {
            let j = i + 1;
            let closed = false;
            while (j < text.length) {
              if (text[j] === "\\") {
                j += 2;
                continue;
              }
              if (text[j] === ch) {
                j++;
                closed = true;
                break;
              }
              j++;
            }
            let cls = "str";
            if (cfg.json && /^\s*:/.test(text.slice(j))) cls = "prop";
            emit(cls, text.slice(i, j));
            i = j;
            if (!closed && cfg.multiline) state.string = ch;
            continue;
          }
          if (cfg.css && ch === "#") {
            const match = /^#[0-9a-fA-F]{3,8}\b/.exec(text.slice(i));
            if (match) {
              emit("num", match[0]);
              i += match[0].length;
              continue;
            }
          }
          if (/[0-9]/.test(ch) && (i === 0 || !/[A-Za-z0-9_$]/.test(text[i - 1]))) {
            const match = /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)/.exec(
              text.slice(i),
            );
            if (match) {
              emit("num", match[0]);
              i += match[0].length;
              continue;
            }
          }
          if (/[A-Za-z_$]/.test(ch)) {
            const match = /^[A-Za-z_$][\w$]*/.exec(text.slice(i));
            const word = match[0];
            let cls = null;
            if (cfg.keywords && cfg.keywords.has(word)) cls = "key";
            else if (cfg.types && cfg.types.has(word)) cls = "type";
            else if (cfg.bool && cfg.bool.includes(word)) cls = "bool";
            else if (/^[A-Z]/.test(word) && word.length > 1) cls = "type";
            else if (/^\s*\(/.test(text.slice(i + word.length))) cls = "fn";
            else if (cfg.css) {
              if (state.cssValue) cls = cfg.valueWords && cfg.valueWords.has(word) ? "key" : null;
              else if (/^\s*:/.test(text.slice(i + word.length))) cls = "attr";
              else cls = "tag";
            }
            emit(cls, word);
            i += word.length;
            continue;
          }
          if (ch === "$" && cfg.vars) {
            const match = /^\$[A-Za-z_][\w]*/.exec(text.slice(i));
            if (match) {
              emit("var", match[0]);
              i += match[0].length;
              continue;
            }
          }
          const op = /^[{}()[\].,;:+\-*/%=<>!&|^~?]+/.exec(text.slice(i));
          if (op) {
            if (cfg.css) {
              if (op[0].includes("{")) state.cssValue = false;
              if (op[0].includes(":")) state.cssValue = true;
              if (op[0].includes(";") || op[0].includes("}")) state.cssValue = false;
            }
            emit("op", op[0]);
            i += op[0].length;
            continue;
          }
          emit(null, ch);
          i++;
        }
        return { html: html || " ", state };
      },
    };
  }

  function tagHtml(tag) {
    const open = /^<\/?([A-Za-z][\w:-]*)/.exec(tag);
    if (!open) return `<span class="tok-op">${esc(tag)}</span>`;
    let html = "";
    const lead = tag.slice(0, open[0].length - open[1].length);
    html += `<span class="tok-op">${esc(lead)}</span><span class="tok-tag">${esc(open[1])}</span>`;
    let i = open[0].length;
    while (i < tag.length) {
      const rest = tag.slice(i);
      const close = /^\/?>/.exec(rest);
      if (close) {
        html += `<span class="tok-op">${esc(close[0])}</span>`;
        break;
      }
      const space = /^\s+/.exec(rest);
      if (space) {
        html += esc(space[0]);
        i += space[0].length;
        continue;
      }
      const attr = /^([A-Za-z_:][\w:.-]*)/.exec(rest);
      if (attr) {
        html += `<span class="tok-attr">${esc(attr[1])}</span>`;
        i += attr[0].length;
        continue;
      }
      const equals = /^=\s*/.exec(rest);
      if (equals) {
        html += `<span class="tok-op">${esc(equals[0])}</span>`;
        i += equals[0].length;
        continue;
      }
      const string = /^("[^"]*"|'[^']*')/.exec(rest);
      if (string) {
        html += `<span class="tok-str">${esc(string[0])}</span>`;
        i += string[0].length;
        continue;
      }
      html += esc(rest[0]);
      i++;
    }
    return html;
  }

  function htmlLexer() {
    return {
      line(text, state) {
        state = state || { comment: false };
        let html = "";
        let i = 0;
        const emit = (cls, value) => {
          if (!value) return;
          html += cls ? `<span class="tok-${cls}">${esc(value)}</span>` : esc(value);
        };
        while (i < text.length) {
          if (state.comment) {
            const end = text.indexOf("-->", i);
            if (end < 0) {
              emit("com", text.slice(i));
              break;
            }
            emit("com", text.slice(i, end + 3));
            i = end + 3;
            state.comment = false;
            continue;
          }
          if (text.startsWith("<!--", i)) {
            state.comment = true;
            continue;
          }
          if (text[i] === "<") {
            const end = text.indexOf(">", i);
            const tag = end < 0 ? text.slice(i) : text.slice(i, end + 1);
            html += tagHtml(tag);
            i += tag.length;
            continue;
          }
          const next = text.indexOf("<", i);
          const chunk = next < 0 ? text.slice(i) : text.slice(i, next);
          emit(null, chunk);
          i += chunk.length;
        }
        return { html: html || " ", state };
      },
    };
  }

  function mdLexer() {
    return {
      line(text, state) {
        state = state || { fence: false };
        if (/^\s*```/.test(text)) {
          state.fence = !state.fence;
          return { html: `<span class="tok-com">${esc(text)}</span>`, state };
        }
        if (state.fence) return { html: `<span class="tok-str">${esc(text)}</span>`, state };
        if (/^#{1,6}\s/.test(text)) return { html: `<span class="tok-key">${esc(text)}</span>`, state };
        if (/^\s*>/.test(text)) return { html: `<span class="tok-com">${esc(text)}</span>`, state };
        let html = esc(text);
        html = html.replace(/`([^`]+)`/g, '<span class="tok-str">`$1`</span>');
        html = html.replace(/\*\*([^*]+)\*\*/g, '<span class="tok-type">**$1**</span>');
        html = html.replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<span class="tok-fn">[$1]($2)</span>');
        html = html.replace(/^(\s*)([-*+]|\d+\.)\s/, '$1<span class="tok-op">$2</span> ');
        return { html: html || " ", state };
      },
    };
  }

  function codeLexer(lang) {
    if (lang === "html") return htmlLexer();
    if (lang === "md") return mdLexer();
    return genericLexer(lang);
  }

  // ---------------------------------------------------------------- events
  codeFilterEl?.addEventListener("input", () => {
    state.codeFilter = codeFilterEl.value;
    renderCodeTree();
  });

  codeFilterEl?.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      codeFilterEl.value = "";
      state.codeFilter = "";
      renderCodeTree();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const first = codeTreeRows.find((row) => row.dataset.path);
      if (first) openCodeFile(first.dataset.path);
    }
  });

  $("#code-refresh")?.addEventListener("click", () => {
    codeLoadFiles(true).then(() => renderCodeTree());
  });

  codeChangesBtn?.addEventListener("click", () => {
    state.codeChangesOnly = !state.codeChangesOnly;
    codePrefsWrite();
    codeUpdateChangesButton();
    renderCodeTree();
  });

  codeDiffBtn?.addEventListener("click", () => {
    if (state.codeActive) openCodeDiff(state.codeActive);
  });

  codeFileBtn?.addEventListener("click", codeExitDiff);

  $("#code-quick-open")?.addEventListener("click", codeQuickOpen);
  $("#code-tab-add")?.addEventListener("click", codeQuickOpen);

  $("#code-wrap")?.addEventListener("click", () => {
    state.codeWrap = !state.codeWrap;
    try {
      localStorage.setItem(CODE_WRAP_KEY, state.codeWrap ? "1" : "0");
    } catch {}
    $("#code-wrap")?.classList.toggle("is-on", state.codeWrap);
    codeContentEl.classList.toggle("is-wrap", state.codeWrap);
    if (state.codeEditing && codeEditEl && codeEditInput) {
      codeEditEl.classList.toggle("is-wrap", state.codeWrap);
      codeEditInput.wrap = state.codeWrap ? "soft" : "off";
      renderCodeEditHighlight();
    }
  });

  codeEditBtn?.addEventListener("click", codeEnterEdit);
  codeSaveBtn?.addEventListener("click", () => codeSave());
  codeCancelBtn?.addEventListener("click", codeCancelEdit);

  $("#code-copy")?.addEventListener("click", () => {
    if (state.codeActive) copyText($("#code-copy"), state.codeActive);
  });

  $("#code-insert")?.addEventListener("click", () => {
    if (!state.codeActive) return;
    activate("chat");
    const draft = $("#draft");
    if (!draft) return;
    draft.value = (draft.value ? draft.value.replace(/\s*$/, " ") : "") + "@" + state.codeActive + " ";
    draft.focus();
    refreshSend();
    updateHint();
  });

  $("#code-external")?.addEventListener("click", () => {
    if (!state.codeActive) return;
    ipc("workspace_open", { path: state.codeActive }).catch(showError);
  });

  $("#code-reload")?.addEventListener("click", () => {
    if (state.codeActive) loadCodeFile(state.codeActive, { keepScroll: true, force: true });
  });

  codeFindInput?.addEventListener("input", codeFindRun);
  codeFindInput?.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      codeFindClose();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      codeFindNext(event.shiftKey ? -1 : 1);
    }
  });
  $("#code-find-next")?.addEventListener("click", () => codeFindNext(1));
  $("#code-find-prev")?.addEventListener("click", () => codeFindNext(-1));
  $("#code-find-close")?.addEventListener("click", codeFindClose);

  codeQuickInput?.addEventListener("input", () => {
    state.codeQuickIndex = 0;
    codeQuickRender();
  });
  codeQuickInput?.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      codeQuickClose();
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      state.codeQuickIndex = Math.min(state.codeQuickIndex + 1, Math.max(0, state.codeQuickMatches.length - 1));
      paintCodeQuickActive();
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      state.codeQuickIndex = Math.max(state.codeQuickIndex - 1, 0);
      paintCodeQuickActive();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const path = state.codeQuickMatches[state.codeQuickIndex];
      if (path) {
        openCodeFile(path, { pin: true });
        codeQuickClose();
      }
    }
  });
  codeQuickEl?.addEventListener("click", (event) => {
    if (event.target === codeQuickEl) codeQuickClose();
  });

  $("#code-splitter")?.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    codeSideDragging = true;
    $("#code-splitter")?.classList.add("is-drag");
    document.body.style.cursor = "col-resize";
    try {
      $("#code-splitter").setPointerCapture(event.pointerId);
    } catch {}
  });

  window.addEventListener("pointermove", (event) => {
    if (!codeSideDragging || !codeSideEl) return;
    const shell = document.querySelector(".code-shell");
    if (!shell) return;
    const rect = shell.getBoundingClientRect();
    const width = Math.max(168, Math.min(480, event.clientX - rect.left));
    state.codeSideWidth = width;
    codeSideEl.style.width = `${width}px`;
    codeSideEl.style.flexBasis = `${width}px`;
  });

  window.addEventListener("pointerup", () => {
    if (!codeSideDragging) return;
    codeSideDragging = false;
    $("#code-splitter")?.classList.remove("is-drag");
    document.body.style.cursor = "";
    try {
      localStorage.setItem(CODE_SIDE_KEY, String(state.codeSideWidth));
    } catch {}
  });

  window.addEventListener(
    "keydown",
    (event) => {
      if (event.defaultPrevented) return;
      const visible = codePageVisible();
      if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "p") {
        if (visible || event.shiftKey) {
          event.preventDefault();
          codeQuickOpen();
        }
        return;
      }
      if (!visible) return;
      if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "f") {
        event.preventDefault();
        codeFindOpen();
        return;
      }
      if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "w") {
        if (state.codeActive) {
          event.preventDefault();
          closeCodeTab(state.codeActive);
        }
        return;
      }
      if (event.altKey && event.key.toLowerCase() === "z") {
        event.preventDefault();
        $("#code-wrap")?.click();
      }
    },
    true,
  );

  function codeRefreshVisible() {
    if (document.hidden || !codePageVisible() || !state.codeActive || state.codeEditing) return;
    if (state.codeContent && state.codeContent.path === state.codeActive) {
      loadCodeFile(state.codeActive, { keepScroll: true, force: true });
    }
  }

  window.addEventListener("focus", codeRefreshVisible);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) codeRefreshVisible();
  });

  // ---------------------------------------------------------------- init
  try {
    const width = parseInt(localStorage.getItem(CODE_SIDE_KEY) || "", 10);
    if (width >= 168 && width <= 480 && codeSideEl) {
      state.codeSideWidth = width;
      codeSideEl.style.width = `${width}px`;
      codeSideEl.style.flexBasis = `${width}px`;
    }
    state.codeWrap = localStorage.getItem(CODE_WRAP_KEY) === "1";
  } catch {}
  if (codeContentEl) codeContentEl.classList.toggle("is-wrap", state.codeWrap);
  $("#code-wrap")?.classList.toggle("is-on", state.codeWrap);
  codeToolbarEditState();
  codeUpdateChangesButton();

  window.__ps.codeActivate = codeActivate;
  window.__ps.codeWorkspaceReset = codeWorkspaceReset;
  window.__ps.codeRefreshAfterWrite = codeRefreshAfterWrite;
  window.__ps.openCodeFile = openCodeFile;
  window.__ps.toolFilePath = toolFilePath;
  window.__ps.showCodeDiff = showCodeDiff;
  window.__ps.codeTeamChanged = codeTeamChanged;
  window.__ps.code = {
    open: openCodeFile,
    close: closeCodeTab,
    find: codeFindOpen,
    quick: codeQuickOpen,
    reload: () => state.codeActive && loadCodeFile(state.codeActive, { force: true }),
    edit: codeEnterEdit,
    save: codeSave,
    cancel: codeCancelEdit,
    debug: () => ({
      active: state.codeActive,
      watch: codeWatchPath,
      stat: codeWatchStat,
      hidden: document.hidden,
      visible: codePageVisible(),
      timer: codeWatchTimer,
      path: state.codeContent && state.codeContent.path,
      image: !!(state.codeContent && state.codeContent.image),
      error: state.codeContent && state.codeContent.error,
      editing: state.codeEditing,
      dirty: state.codeEditDirty,
      changes: Object.keys(state.codeChanges || {}).length,
      changesOnly: !!state.codeChangesOnly,
      diff: !!state.codeDiffMode,
      git: !!state.codeGit,
    }),
  };
})();
