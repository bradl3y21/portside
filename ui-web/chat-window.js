// Portside chat-only window. This is the detached chat surface: transcript,
// composer, tool cards and approvals, without the tabs, sidebar or panels.

(() => {
  "use strict";

  const $ = (sel) => document.querySelector(sel);
  const transcript = $("#transcript");
  const draft = $("#draft");
  const status = $("#status");
  const activity = $("#activity");
  const approval = $("#approval");
  const approvalTitle = $("#approval-title");
  const approvalBody = $("#approval-body");
  const teamBoard = $("#team-board");
  const teamBoardList = $("#team-board-list");
  const teamBoardCount = $("#team-board-count");

  let seq = 0;
  const waiting = new Map();
  const state = {
    entries: [],
    chatId: "",
    title: "",
    generating: false,
    approvalId: 0,
    compacting: false,
    team: [],
    teamChat: false,
  };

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

  function setStatus(text, detail) {
    status.textContent = detail ? `${text} · ${detail}` : text || "";
    status.title = detail || "";
  }

  function setBusy(busy) {
    state.generating = !!busy;
    $("#send").hidden = state.generating;
    $("#stop").hidden = !state.generating;
    draft.disabled = false;
  }

  function setActivity(text) {
    activity.hidden = !text;
    activity.textContent = text || "";
  }

  function roleLabel(role) {
    return (
      {
        you: "you",
        assistant: "portside",
        tool: "tool",
        web: "web",
        torrents: "torrents",
        subagent: "subagent",
      }[role] || role
    );
  }

  function appendThought(el, reasoning, label, current = false) {
    if (!reasoning) return;
    const chip = document.createElement("button");
    chip.className = "thought";
    chip.textContent = label || "Thinking...";
    const box = document.createElement("div");
    box.className = "reasoning";
    box.textContent = reasoning;
    box.hidden = true;
    if (current) box.dataset.current = "1";
    chip.addEventListener("click", () => {
      box.hidden = !box.hidden;
      chip.classList.toggle("open", !box.hidden);
    });
    el.append(chip, box);
  }

  function toolEl(tool) {
    const details = document.createElement("details");
    details.className = "tool";
    details.dataset.ok = tool.ok ? "true" : "false";
    const summary = document.createElement("summary");
    summary.textContent = tool.running
      ? `${tool.name} running…`
      : `${tool.name} ${tool.ok ? "done" : "failed"}`;
    const pre = document.createElement("pre");
    let body = tool.args || "";
    if (tool.result) {
      body += body ? "\n\n" : "";
      body += tool.result;
    }
    pre.textContent = body;
    details.append(summary, pre);
    return details;
  }

  function bubbleEl(entry, idx) {
    const el = document.createElement("article");
    el.className = "bubble";
    el.dataset.role = entry.role || "assistant";
    el.dataset.idx = String(idx);

    const role = document.createElement("div");
    role.className = "role";
    role.textContent = roleLabel(entry.role);
    el.append(role);

    for (const round of entry.rounds || []) {
      appendThought(el, round.reasoning, round.thought || "Thought");
      if (round.text) {
        const body = document.createElement("div");
        body.className = "body";
        body.textContent = round.text;
        el.append(body);
      }
      if (round.tools && round.tools.length) {
        for (const tool of round.tools) el.append(toolEl(tool));
      }
    }

    appendThought(el, entry.reasoning, entry.thought, true);

    if (entry.image) {
      const img = document.createElement("img");
      img.alt = "";
      img.src = `data:${entry.image.mime};base64,${entry.image.data}`;
      el.append(img);
    }

    if (entry.text) {
      const body = document.createElement("div");
      body.className = "body";
      body.textContent = entry.text;
      el.append(body);
    }

    if (entry.tools && entry.tools.length) {
      for (const tool of entry.tools) el.append(toolEl(tool));
    }

    if (entry.working) {
      const working = document.createElement("div");
      working.className = "working";
      working.textContent = "waiting for the model...";
      el.append(working);
    }

    if (entry.stopped) {
      const stats = document.createElement("div");
      stats.className = "stats";
      stats.textContent = "stopped";
      el.append(stats);
    } else if (entry.stats) {
      const stats = document.createElement("div");
      stats.className = "stats";
      stats.textContent = entry.stats;
      el.append(stats);
    }
    return el;
  }

  function renderTranscript(entries) {
    state.entries = Array.isArray(entries) ? entries : state.entries;
    transcript.replaceChildren();
    state.entries.forEach((entry, idx) => transcript.append(bubbleEl(entry, idx)));
    transcript.scrollTop = transcript.scrollHeight;
  }

  function replaceBubble(idx) {
    const entry = state.entries[idx];
    const old = transcript.querySelector(`.bubble[data-idx="${idx}"]`);
    if (!entry || !old) return;
    old.replaceWith(bubbleEl(entry, idx));
  }

  function setChatTitle(chats, chatId) {
    const found = (chats || []).find((chat) => chat.id === chatId);
    if (found) {
      state.title = found.title;
      $("#chat-title").textContent = found.title;
      document.title = `Portside · ${found.title}`;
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
      status.textContent = `${member.status}${age}`;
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

  function refreshTeam() {
    ipc("subagents")
      .then((data) => {
        state.team = data.children || [];
        renderTeamBoard();
      })
      .catch(() => {});
  }
  setInterval(refreshTeam, 1500);


  function applyBoot(d) {
    state.chatId = d.chat_id || "";
    state.teamChat = !!(d.session && d.session.team);
    $("#project").textContent = d.project_name || "";
    $("#model").textContent = d.model_name || "";
    setStatus(
      d.server && d.server.ready ? d.server.status || "ready" : "server not running",
      d.server && d.server.detail,
    );
    setBusy(!!d.generating);
    setChatTitle(d.chats, state.chatId);
    renderTranscript(d.entries);
    refreshTeam();
  }

  function applyReply(d) {
    if (!d) return;
    state.chatId = d.chat_id || state.chatId;
    if (d.session) state.teamChat = !!d.session.team;
    setBusy(!!d.generating);
    setChatTitle(d.chats, state.chatId);
    renderTranscript(d.entries);
    setStatus(d.status || "ready", d.detail || "");
    renderTeamBoard();
    refreshTeam();
  }

  function sendPrompt() {
    if (state.generating) return;
    const text = draft.value.trim();
    if (!text) return;
    draft.value = "";
    setActivity("");
    ipc("send", { text })
      .then((d) => {
        applyReply(d);
        setBusy(!!d.generating);
        draft.focus();
      })
      .catch((e) => setStatus("error", e.message));
  }

  function answerApproval(ok, session = false) {
    const id = state.approvalId;
    state.approvalId = 0;
    approval.hidden = true;
    if (id) ipc("approval", { id, ok, session }).catch((e) => setStatus("error", e.message));
  }

  const events = {
    delta(d) {
      if (!d) return;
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
      if (d.reasoning) entry.reasoning = (entry.reasoning || "") + (d.text || "");
      else entry.text = (entry.text || "") + (d.text || "");
      replaceBubble(d.idx);
      transcript.scrollTop = transcript.scrollHeight;
    },

    reset(d) {
      const entry = state.entries[d.idx];
      if (!entry) return;
      entry.working = true;
      entry.stats = "";
      replaceBubble(d.idx);
    },

    roundend(d) {
      if (!d || !d.entry) return;
      state.entries[d.idx] = d.entry;
      replaceBubble(d.idx);
    },

    replace(d) {
      const entry = state.entries[d.idx];
      if (!entry) return;
      entry.text = d.text || "";
      entry.reasoning = d.reasoning || "";
      entry.working = false;
      replaceBubble(d.idx);
    },

    append(d) {
      if (!d || !d.entry) return;
      state.entries.push(d.entry);
      transcript.append(bubbleEl(d.entry, d.idx));
      transcript.scrollTop = transcript.scrollHeight;
    },

    tool(d) {
      if (!d || !d.tool) return;
      const entry = state.entries[d.idx];
      if (!entry) return;
      entry.tools = entry.tools || [];
      let at = entry.tools.findIndex((tool) => tool.id === d.tool.id);
      if (at >= 0) entry.tools[at] = d.tool;
      else entry.tools.push(d.tool);
      replaceBubble(d.idx);
    },

    status(d) {
      if (!d) return;
      setStatus(d.status || "", d.detail || "");
      if (/^compacting/i.test(d.status || "")) state.compacting = true;
      if (/^compacted|^compact failed|^nothing to compact/i.test(d.status || "")) {
        state.compacting = false;
      }
    },

    done(d) {
      applyReply(d);
      setActivity("");
      setBusy(false);
    },

    failed(d) {
      if (!d) return;
      renderTranscript(d.entries);
      setBusy(false);
      setStatus(d.status || "failed", d.detail || "");
    },

    approval(d) {
      if (!d) return;
      state.approvalId = Number(d.id) || 0;
      approvalTitle.textContent = d.title || "Approval";
      approvalBody.textContent = d.body || "";
      approval.hidden = false;
      window.focus();
      $("#approval-allow").focus();
    },

    approval_closed() {
      state.approvalId = 0;
      approval.hidden = true;
    },

    compaction(d) {
      if (!d) return;
      state.compacting = !!d.active;
      if (d.active) setActivity(d.detail ? `compacting · ${d.detail}` : "compacting…");
      else setActivity("");
    },

    compacted(d) {
      state.compacting = false;
      setActivity("");
      if (d) {
        if (d.entries) renderTranscript(d.entries);
        setStatus(d.status || "", d.detail || "");
      }
    },

    sources(d) {
      if (!d) return;
      const text = String(d.text || "").trim();
      if (text) setActivity(text.split("\n").slice(0, 2).join(" · "));
    },

    server(d) {
      if (!d) return;
      setStatus(d.ready ? d.status || "ready" : "server not running", d.detail || "");
    },

    session(d) {
      if (!d) return;
      const ctx = Number(d.ctx || 0);
      const max = Number(d.max || 0);
      if (max > 0) $("#meter").textContent = `ctx ${ctx} / ${max}`;
    },

    chats(d) {
      if (Array.isArray(d)) setChatTitle(d, state.chatId);
    },
  };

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

  $("#send").addEventListener("click", sendPrompt);
  $("#stop").addEventListener("click", () => ipc("stop").catch((e) => setStatus("error", e.message)));
  $("#approval-allow").addEventListener("click", () => answerApproval(true));
  $("#approval-session").addEventListener("click", () => answerApproval(true, true));
  $("#approval-deny").addEventListener("click", () => answerApproval(false));
  window.__psApprove = (ok, session = false) => answerApproval(!!ok, !!session);
  $("#new-chat").addEventListener("click", () => {
    ipc("new_chat")
      .then((d) => applyReply(d))
      .catch((e) => setStatus("error", e.message));
  });

  draft.addEventListener("input", () => {
    draft.style.height = "auto";
    draft.style.height = `${Math.min(draft.scrollHeight, 220)}px`;
  });
  draft.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      sendPrompt();
    }
  });
  addEventListener("keydown", (event) => {
    if (approval.hidden) return;
    if (event.key === "Escape") {
      event.preventDefault();
      answerApproval(false);
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      answerApproval(true);
    }
  });

  ipc("boot").then(applyBoot).catch((e) => setStatus("boot failed", e.message));
})();
