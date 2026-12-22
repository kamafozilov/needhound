import { publicNavigation } from "/access.js";

const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const dialog = $("#schedule");
const status = $("#status");
publicNavigation("schedule");
let state, offer, ticket, opened = false;

async function request(method, path = "", body) {
  const response = await fetch(`/api/public/schedule${path}`, {
    method, mode: "same-origin",
    headers: {
      "X-NeedHound-Session": $('meta[name="needhound-session"]').content,
      "Content-Type": "application/json",
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) throw new Error(String(response.status));
  if (response.status !== 204) return response.json();
}

function element(tag, text, className) {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
}

const date = seconds => new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
const every = hours => hours === 168 ? "Every 7 days" : `Every ${hours} hours`;
const source = { discover: "Discover · Public topic", github: "GitHub · Public repository", folder: "Local folder" };

function mode(s) {
  if (s.scope_changed) return "Paused · Scope changed";
  return s.hours ? `Review first · ${every(s.hours)}` : "Manual";
}

function reason(target) {
  if (target.source === "folder") return "Choose it again in Local folder to set up";
  if (target.source === "github") return "Read it in GitHub in this launch to set up";
  return "Complete a search in Discover first";
}

function detail(target) {
  const s = target.schedule;
  if (s.pending) return `Ready to review · Collected ${date(s.updated)}`;
  if (s.hours && !s.scope_changed) {
    return `${s.due < state.now ? "Last due" : "Next slot"} ${date(s.due)}`;
  }
  if (s.status) return `${s.status} · ${date(s.updated)}`;
  return target.eligible ? "No schedule" : reason(target);
}

function renderRunner() {
  const { runner } = state;
  const button = $("#runner-switch");
  button.disabled = false;
  button.textContent = runner.active ? "Stop runner" : "Start runner";
  button.setAttribute("aria-pressed", runner.active);
  $("#runner-state").textContent = runner.active ? `Runner on since ${date(runner.started)}` :
    runner.failure || "Runner off";
  $("#runner-state").className = runner.active ? "accent" : runner.failure ? "attention" : "";
}

function row(target, action) {
  const item = element("div", "", "target");
  item.dataset.target = `${target.kind}:${target.target}`;
  const name = element("div", "");
  name.append(element("strong", target.name), element("small", source[target.source]));
  const button = element("button", action, "secondary");
  button.onclick = () => perform(() => open(target, action === "Inspect"));
  item.append(name, element("span", mode(target.schedule), "mode"), element("span", detail(target), "detail"), button);
  return item;
}

function render() {
  renderRunner();
  const ready = state.targets.filter(t => t.schedule.pending);
  $("#ready").hidden = !ready.length;
  $("#ready-title").textContent = `Ready to review (${ready.length})`;
  $("#ready-list").replaceChildren(...ready.map(t => row(t, "Inspect")));
  const targets = [...state.targets].sort((a, b) => (b.eligible - a.eligible) || a.name.localeCompare(b.name));
  $("#target-count").textContent = `${targets.length} saved`;
  $("#targets").replaceChildren(...(targets.length ? targets.map(t => row(t, "Edit")) :
    [element("p", "No targets yet. Complete a search in Discover, or read a folder or a GitHub repository.", "empty")]));
  status.textContent = "";
}

async function load() {
  state = await request("GET");
  render();
}

async function perform(action) {
  const controls = document.querySelectorAll("button, select");
  controls.forEach(control => control.disabled = true);
  try {
    await action();
  } catch {
    if (dialog.open) {
      screen("manage");
      for (const id of ["#schedule-manage", "#schedule-review", "#schedule-draft", "#schedule-summary"]) $(id).hidden = true;
      $("#schedule-next").hidden = $("#stop-schedule").hidden = $("#discard").hidden = true;
      $("#schedule-back").textContent = "Close";
      $("#schedule-back").onclick = () => dialog.close();
      $("#schedule-error").textContent = "Could not confirm this change. It may have changed in another tab or the review expired. Close and check the saved state.";
    } else {
      status.textContent = "Could not confirm this change. Refresh to check the saved state.";
    }
    offer = ticket = null;
    try { await load(); } catch { status.textContent = "Could not read schedules. Refresh to try again."; }
  } finally {
    controls.forEach(control => control.disabled = false);
  }
}

function screen(id, title, name, action, fn) {
  if (title) $("#schedule-title").textContent = title;
  $("#schedule-error").textContent = "";
  for (const node of dialog.querySelectorAll("article > div")) node.hidden = node.id !== `schedule-${id}`;
  for (const node of dialog.querySelectorAll(".schedule-topic")) node.textContent = name ?? "";
  const next = $("#schedule-next");
  next.hidden = !action;
  next.textContent = action ?? "";
  next.onclick = () => perform(fn);
  $("#stop-schedule").hidden = $("#discard").hidden = true;
  $("#schedule-back").textContent = id === "manage" || id === "summary" ? "Close" : "Cancel";
  $("#schedule-back").onclick = () => perform(close);
  if (!dialog.open) dialog.showModal();
  $("#schedule article").scrollTop = 0;
}

async function close() {
  const prior = offer ? ["/review", offer] : ticket ? ["/pending", ticket] : null;
  offer = ticket = null;
  dialog.close();
  if (prior) {
    const [path, { kind, target, nonce }] = prior;
    await request("DELETE", path, { kind, target, nonce });
  }
  await load();
}

function sources(consent) {
  const box = $("#review-sources");
  $("#review-network").hidden = consent.project?.scope.source.kind === "folder";
  if (consent.scope) {
    const github = element("section", "");
    github.append(element("h4", "Public GitHub issues"), element("p", consent.scope.github), element("code", consent.scope.query));
    const ask = element("section", "");
    ask.append(element("h4", "Ask HN · Filter locally, no topic sent"), element("p", consent.scope.ask));
    box.replaceChildren(github, ask);
    return;
  }
  const { source: origin, files } = consent.project.scope;
  if (origin.root) {
    const rules = origin.rules.map(rule => rule.name).join(", ");
    const folder = element("section", "");
    folder.append(element("h4", `Folder · ${origin.root}`),
      element("p", `Files: ${files.join(", ")}. Each run reads their current contents, including uncommitted edits, up to 64 KiB each. It reads no other project files${rules ? ` except the ignore rules in ${rules}` : ""}.`),
      element("p", "A moved or replaced folder, a missing or unsafe file or a changed ignore rule pauses this schedule until you review the folder again."));
    box.replaceChildren(folder);
    return;
  }
  const repository = element("section", "");
  repository.append(element("h4", `GitHub · ${origin.repository}`),
    element("p", `Repository ID ${origin.repository_id} · Default branch ${origin.branch}. A changed name, ID or branch pauses this schedule.`),
    element("p", `Files: ${files.join(", ")}. Each run pins one commit and reads only these root files, up to 64 KiB each.`));
  box.replaceChildren(repository);
}

function open(target, inspect) {
  const s = target.schedule;
  const title = { discover: "Discover schedule", github: "Repository schedule", folder: "Folder schedule" }[target.source];
  if (inspect || s.pending) return draft(target);
  screen("manage", title, target.name, target.eligible ? "Review schedule" : null, async () => {
    const hours = Number($("#hours").value);
    offer = await request("PUT", "/review", { kind: target.kind, target: target.target, version: s.version, hours });
    screen("review", "Review first", target.name, s.hours ? "Replace schedule" : "Enable schedule", async () => {
      const { kind, nonce } = offer;
      offer = null;
      await request("POST", "/review", { kind, target: target.target, nonce });
      await load();
      open(state.targets.find(t => t.kind === target.kind && t.target === target.target));
    });
    $("#first-run").textContent = `${every(hours)} · First slot: ${date(offer.consent.first)}`;
    sources(offer.consent);
  });
  $("#schedule-state").textContent = s.scope_changed ? "Paused · Scope changed. Review again." :
    !s.hours ? "Manual · No recurring collection" :
    `Review first · ${every(s.hours)} · ${s.due < state.now ? "Last due" : "Next slot"}: ${date(s.due)}`;
  $("#schedule-last").textContent = s.status ? `Last update: ${s.status} · ${date(s.updated)}` : "";
  $("#schedule-help").textContent = !target.eligible ? `${reason(target)}.` +
    (target.kind === "project" ? " Only a successful read in this launch can prepare a schedule." : "") :
    "Review first collects within the approved scope only. Results wait here for your review. No automatic sharing.";
  $("#interval").hidden = !target.eligible;
  $("#hours").value = s.hours || 24;
  const stop = $("#stop-schedule");
  stop.hidden = !s.hours;
  stop.onclick = () => perform(async () => {
    await request("POST", "/stop", { kind: target.kind, target: target.target, version: s.version });
    await load();
    open(state.targets.find(t => t.kind === target.kind && t.target === target.target));
  });
}

async function draft(target) {
  const { kind } = target;
  ticket = await request("PUT", "/pending", { kind, target: target.target, version: target.schedule.version });
  const { view } = ticket;
  const decide = keep => async () => {
    const { nonce } = ticket;
    ticket = null;
    const result = await request("POST", "/pending", { kind, target: target.target, nonce, keep });
    await load();
    if (result) return summary(target, result);
    dialog.close();
    status.textContent = keep ? "Kept in Discover as the new complete search." : "Discarded. The saved search is unchanged.";
  };
  screen("draft", "Ready to review", target.name, kind === "discover" ? "Keep in Discover" : "Use summary", decide(true));
  $("#discard").hidden = false;
  $("#discard").onclick = () => perform(decide(false));
  const reports = $("#draft-reports");
  if (kind === "discover") {
    $("#draft-count").textContent = `GitHub: ${view.github.count} · Ask HN: ${view.ask.count} · ${view.leads.length} leads · ${date(ticket.updated)}`;
    $("#draft-help").textContent = "Keep replaces the last complete search and invalidates its sharing review. Discard leaves it unchanged. Neither shares anything. Links open in your browser session.";
    reports.replaceChildren(...view.leads.flatMap(group => group.map(report => {
      const item = element("section", "");
      const link = element("a", `${report.id} ↗`);
      link.href = report.url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      item.append(element("h4", report.title), element("p", report.excerpt || "Title only. No excerpt available."), link);
      return item;
    })));
  } else {
    $("#draft-count").textContent = [view.repository ?? view.root, view.commit, date(ticket.updated)].filter(Boolean).join(" · ");
    $("#draft-help").textContent = `Files: ${view.files.join(", ")}. Use summary opens these observations here. Discard keeps the last result. Neither shares anything.`;
    reports.replaceChildren(...view.facts.map(fact => {
      const item = element("section", "");
      item.append(element("h4", fact.split(":")[0]), element("p", fact.slice(fact.indexOf(":") + 2)));
      return item;
    }));
  }
}

function summary(target, { snapshot, recorded, github }) {
  screen("summary", "Scheduled summary", target.name);
  $("#summary-state").textContent = github ?
    `Read at commit ${github.commit}. These observations are not a recommendation. No agent received them.` :
    "These observations are not a recommendation. No agent received them.";
  $("#summary-facts").replaceChildren(...snapshot.facts.map(fact => {
    const item = element("section", "");
    item.append(element("h4", fact.split(":")[0]), element("p", fact.slice(fact.indexOf(":") + 2)));
    return item;
  }));
  $("#summary-recorded").textContent = recorded ?
    `An earlier result used these exact observations.${github ? " Open it in GitHub → Saved results." : ""}` :
    "No recorded result uses these exact observations.";
}

function sidebar(rail) {
  $("nav").classList.toggle("rail", rail);
  $("#toggle").setAttribute("aria-expanded", !rail);
}
sidebar(compact.matches);
$("#toggle").onclick = () => sidebar(!$("nav").classList.contains("rail"));
compact.onchange = () => sidebar(compact.matches);
dialog.oncancel = event => {
  event.preventDefault();
  $("#exit-schedule").click();
};
$("#exit-schedule").onclick = () => perform(close);
$("#refresh").onclick = () => perform(load);
$("#runner-switch").onclick = () => perform(async () => {
  state.runner = await request("PUT", "/runner", { active: !state.runner.active });
  await load();
});

try {
  await load();
  const wanted = decodeURIComponent(location.hash.slice(1));
  const target = state.targets.find(t => `${t.kind}:${t.target}` === wanted);
  if (target && !opened) {
    opened = true;
    perform(() => open(target));
  }
} catch {
  status.textContent = "Could not read schedules. Refresh to try again.";
}
