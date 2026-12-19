import { publicNavigation, settings, timeLeft } from "/access.js";

const $ = selector => document.querySelector(selector);
const reviews = !!$("#settings");
const browsing = publicNavigation("home");
const compact = matchMedia("(max-width: 1199px)");
const panel = $("#details");
const list = $("#ideas");
const notice = $("#notice");
const labels = { active: "Active", saved: "Saved", dismissed: "Dismissed", implemented: "Implemented" };
let projects = [], ideas = [], pending = [], visible = [];
let view = "home", tab = "all", selected;

async function request(path = "", body, method = body ? "PUT" : "GET") {
  const response = await fetch(`/api/library${path}`, {
    method, mode: "same-origin",
    headers: {
      "X-NeedHound-Session": $('meta[name="needhound-session"]').content,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(String(response.status));
  return response.status === 204 ? null : response.json();
}

function element(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}

function projectFor(idea) {
  return projects.find(p => p.id === idea.project_id);
}

function state(idea) {
  return idea.history[0]?.state ?? "active";
}

function active(idea) {
  return ["active", "saved"].includes(state(idea));
}

function resolved(idea) {
  return !!idea.checks[0]?.source;
}

function eligible(idea) {
  return active(idea) && !resolved(idea);
}

function showUpdated(idea) {
  if (eligible(idea)) navigate("home", "all", idea.id);
  else navigate("library", resolved(idea) ? "resolved" : state(idea), idea.id);
}

const localDate = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "medium" });
function instant(value) {
  if (!value) return 0;
  return Date.parse(value.includes("T") ? value : value.replace(" ", "T") + "Z") || 0;
}

function checked(page) {
  return Math.max(instant(page?.ask?.checked), instant(page?.github?.checked));
}

function lastActivity(item) {
  return Math.max(instant(item.analysis?.received), instant(item.analysis?.assessed), instant(item.read?.updated),
    instant(item.updated), checked(item.partial), checked(item.complete), (item.schedule?.updated || 0) * 1000);
}

function activityRow(item, dialog) {
  const { project_id, name, github, read, partial, complete, analysis } = item;
  const row = element("section", "");
  const target = !project_id ? "Discover" : github ? "GitHub" : "Folder";
  row.append(element("h3", `${target} · ${name}${project_id ? ` · ${project_id.slice(0, 8)}` : ""}`));
  function line(label, time, attention) {
    const title = element("h4", label);
    if (attention) title.className = "attention";
    if (time) title.append(" ", element("time", localDate.format(time)));
    row.append(title);
  }
  if (project_id) {
    const status = {
      complete: `Read complete · ${read?.used} used, ${read?.skipped} skipped`,
      skipped: `No usable files · ${read?.skipped} skipped`,
      incomplete: "Read incomplete · May still be running",
      failed: "File read failed",
    };
    line(read ? status[read.status] : "No read history", instant(read?.updated), read && read.status !== "complete");
    const s = item.schedule;
    if (s.version) {
      const mode = s.scope_changed ? "Paused · Scope changed" : s.hours ? `Review first · Every ${s.hours}h` : "Manual";
      line(mode, null, s.scope_changed);
      if (s.status) line(`Schedule · ${s.status}`, s.updated * 1000, s.pending || s.status.startsWith("Paused"));
      if (s.status === "Unfinished") row.append(element("p", "The read may still be running or was interrupted. A claimed slot is not replayed."));
      if (s.pending && reviews) row.append(element("p", "Inspect or discard offline before another read:"),
        element("code", `needhound serve --draft ${project_id}`));
      if (s.hours) {
        if (reviews && !s.pending && !s.scope_changed) {
          const label = s.due * 1000 < Date.now() ? "Last due" : "Next slot";
          row.append(element("p", `${label}: ${localDate.format(s.due * 1000)} · Separate runner required:`),
            element("code", "needhound run-schedules --projects"));
        }
        const stop = element("button", "Switch to Manual");
        stop.className = "accent";
        stop.onclick = async () => {
          stop.disabled = true;
          try {
            await request(`/schedule/${project_id}/${s.version}`, undefined, "DELETE");
            const fresh = (await request("/activity")).find(entry => entry.project_id === project_id);
            Object.assign(item, fresh);
            row.replaceWith(activityRow(item, dialog));
          } catch {
            stop.textContent = "Could not confirm. Reopen Activity.";
          }
        };
        row.append(stop);
      } else if (reviews && !s.pending) row.append(element("p", "Start a new project review to approve another schedule."));
    }
  } else {
    const s = item.schedule;
    if (s.version) {
      const mode = s.scope_changed ? "Paused · Scope changed" : s.hours ? `Review first · Every ${s.hours}h` : "Manual";
      line([mode, s.status].filter(Boolean).join(" · "), s.updated * 1000, s.pending || s.scope_changed);
      if (reviews) row.append(element("p", "Open Schedule in needhound serve --discover to inspect this topic. Only a separate runner collects."));
    }
    if (partial) {
      const failed = partial.github?.error && partial.ask?.error;
      line(failed ? "Collection failed" : "Collection incomplete",
        instant(item.updated) || checked(partial), true);
    }
    const page = partial || complete;
    const source = p => !p ? "no saved response" : p.error || `${p.count} found`;
    row.append(element("p", `${s.version ? "Discover history · " : ""}GitHub: ${source(page.github)} · Ask HN: ${source(page.ask)}`));
    if (complete) {
      const empty = !complete.ask.count && !complete.github.count;
      const label = partial ? "Last complete collection" : [
        "Collected", empty && "No matches", item.unchanged && "Unchanged evidence",
      ].filter(Boolean).join(" · ");
      line(label, checked(complete));
    }
  }
  const outcomes = {
    recommendation: "Recommendation", candidate: "Candidate", supported: "Confirmed need",
    solved: "Already solved", insufficient_evidence: "Insufficient evidence",
  };
  const earlier = analysis?.current === false;
  const outcome = analysis ? outcomes[analysis.kind] + (earlier ? " · Earlier evidence" : "") : null;
  line(analysis ? `Last analysis · ${outcome}` : "No recorded analysis", instant(analysis?.received));
  if (analysis?.assessment) line(`Your check · ${outcomes[analysis.assessment]}`, instant(analysis.assessed));
  else if (analysis?.kind === "candidate" && !earlier) line("Needs your review in Discover", null, true);
  if (analysis?.idea_id) {
    const open = element("button", "Open current idea ↗");
    open.className = "accent";
    open.onclick = async () => {
      open.disabled = true;
      try {
        const data = await request();
        const idea = data.ideas.find(i => i.id === analysis.idea_id);
        if (!dialog.open) return;
        if (!idea) throw new Error();
        ({ ideas, projects, pending } = data);
        dialog.close();
        showUpdated(idea);
      } catch {
        open.textContent = "Could not open this idea. Refresh the library.";
      }
    };
    row.append(open);
  }
  if (!reviews) return row;
  const steps = element("details", "");
  steps.append(element("summary", partial ? "Review missing sources" : project_id ? "Project commands" : "Open local history"));
  if (project_id) {
    if (analysis) steps.append(element("p", "Read all recorded results offline:"),
      element("code", `needhound serve --results ${project_id}`));
    steps.append(element("p", github ? "Verify the repository and commit before a new read:" :
      "Replace the path with the project folder. Review the file list again:"),
    element("code", `needhound serve ${github ? `--github ${name}` : "--project /absolute/path"}`));
  } else {
    steps.append(element("code", "needhound serve --discover"),
      element("p", `Select “${name}” in Local history.` + (partial ?
        " If collection stopped, choose Review retry and confirm only the missing sources." :
        " Review saved reports and results without collecting again.")));
    const page = partial || complete;
    for (const [label, source] of [["GitHub", page.github], ["Ask HN", page.ask]]) {
      if (source) steps.append(element("p", `${label} checked: ${localDate.format(instant(source.checked))}`));
    }
  }
  steps.open = !!partial || !!read && read.status !== "complete";
  row.append(steps);
  return row;
}

async function activity() {
  document.body.append($("#activity-panel").content.cloneNode(true));
  const dialog = $("#activity-log"), feed = $("#activity-list"), filter = dialog.querySelector("select");
  dialog.querySelector("button").onclick = () => dialog.close();
  dialog.onclose = () => dialog.remove();
  dialog.showModal();
  try {
    const entries = await request("/activity");
    entries.sort((a, b) => lastActivity(b) - lastActivity(a));
    if (!entries.length) {
      feed.textContent = reviews ? "No activity recorded. Start a folder, GitHub or Discover review in a separate launch." :
        "No activity recorded. Opening this library doesn’t start any reviews or schedules.";
      return;
    }
    for (const [index, item] of entries.entries()) {
      const label = item.project_id ? `${item.name} · ${item.project_id.slice(0, 8)}` : `Discover · ${item.name}`;
      filter.add(new Option(label, index));
    }
    filter.onchange = () => {
      const items = filter.value ? [entries[filter.value]] : entries;
      feed.replaceChildren(...items.map(item => activityRow(item, dialog)));
      feed.scrollTop = 0;
    };
    filter.onchange();
  } catch {
    feed.textContent = "Could not read activity. Close and reopen Activity to try again.";
  }
}

function caption(idea) {
  const summary = idea.recommendation?.summary;
  const reply = idea.analysis?.reply;
  return summary ?? { title: reply.title, observation: reply.need, proposal: reply.proposal, gap: reply.gap };
}

function targetFor(idea) {
  return {
    idea_id: idea.id, revision: idea.revision, project_id: idea.project_id,
    decision_version: idea.history[0]?.version ?? 0,
  };
}

function changeLines({ changes }) {
  return changes.flatMap(({ id, before, after, repeated }) => {
    const label = !after ? "Not cited this time" : repeated ? "Seen before" : before ? "Changed" : "Added";
    const lines = [element("h4", `${label} · ${id}`)];
    if (before) lines.push(element("p", `Before: ${before}`));
    if (after) lines.push(element("p", `${before ? "Now: " : ""}${after}`));
    return lines;
  });
}

function describeResult(node, idea) {
  const { title, observation, proposal, gap } = caption(idea);
  const source = idea.analysis?.reviewed.selection.topic ?? projectFor(idea)?.name;
  const details = element("details", "");
  const alternative = idea.recommendation?.alternative;
  const comparison = alternative ? `${alternative.id}: ${alternative.text}` :
    `${idea.analysis.reply.alternative}: ${idea.analysis.reply.existing_capability}`;
  details.append(element("summary", `Evidence and gap · ${source} · ${idea.recorded_at} UTC`),
    element("h4", title), element("p", comparison), element("p", `Reported gap: ${gap}`));
  for (const r of idea.recommendation?.reports ?? []) details.append(element("p", `${r.id}: ${r.text}`));
  if (idea.github) details.append(element("small", idea.github.commit));
  if (idea.analysis) {
    const { reports, comparison } = idea.analysis.reply;
    for (const r of reports) details.append(element("p", `Need · ${r.id}: “${r.quote}”`));
    details.append(element("p", `Comparison · ${comparison.id}: “${comparison.quote}”`));
    const { source, observation } = idea.analysis.assessment;
    details.append(element("p", `Original check · ${source}: ${observation}`));
  }
  if (idea.project_id) details.append(element("small", `Project: ${idea.project_id}`));
  if (idea.id) details.append(element("small", `Revision ${idea.revision} · ${idea.id}`));
  node.replaceChildren(element("p", observation), element("p", proposal), details);
}

function matchResults(queue) {
  document.body.append($("#matching").content.cloneNode(true));
  const dialog = $("#match"), incoming = $("#incoming"), existing = $("#existing");
  const delta = $("#difference"), error = $("#match-error");
  const separate = $("#separate"), link = $("#link"), advance = $("#advance");
  const same = $("#same");
  same.onchange = () => {
    link.disabled = advance.disabled = !same.checked;
    separate.disabled = same.checked;
  };
  let result, match, generation = 0;
  for (const item of queue) {
    const source = projectFor(item)?.name ?? "Discover";
    incoming.add(new Option(`${source} · ${caption(item).title}`, item.snapshot));
  }
  const submit = body => request(`/review/${result.snapshot}`, body);
  function invalidate(reason) {
    same.checked = false;
    incoming.disabled = existing.disabled = same.disabled = separate.disabled = link.disabled = advance.disabled = true;
    error.textContent = reason.message === "409" ?
      "The result, decision or gap check changed. Refresh and compare again before linking." :
      "Could not verify this review. Refresh to check the library.";
    error.scrollIntoView({ block: "nearest" });
    $("#later").textContent = "Close and refresh";
    $("#later").onclick = () => {
      dialog.close();
      $("#refresh").click();
    };
  }
  async function compare() {
    const current = ++generation;
    const idea = ideas.find(i => i.id === existing.value);
    const check = idea.checks[0];
    match = { target: targetFor(idea), gap_version: check?.version ?? 0 };
    const status = $("#gap-status");
    const finding = resolved(idea) ? `Gap resolved · ${check.source}` :
      check ? "Gap reopened" : "No upstream fix confirmed";
    const effect = eligible(idea) ? "Linking keeps this idea on Home." : "Linking keeps this idea off Home.";
    status.replaceChildren(element("h4", finding), element("p", effect));
    if (check) status.append(element("small", `Checked ${check.checked} UTC · Revision ${check.revision}`));
    describeResult($("#old-result"), idea);
    error.textContent = "";
    delta.textContent = "Checking reviewed evidence...";
    same.checked = false;
    same.disabled = true;
    same.onchange();
    advance.hidden = true;
    try {
      const diff = await submit({ action: "compare", ...match });
      if (current !== generation) return;
      delta.replaceChildren(element("h3", diff.can_advance ? "What changed" : "No newer evidence"),
        ...changeLines(diff), element("small", diff.can_advance ?
          "Update only if the change matters. Link only keeps the current revision." :
          "Wording, older results and repeated observations don’t change the revision."));
      same.disabled = false;
      advance.hidden = !diff.can_advance;
    } catch (reason) {
      if (current === generation) {
        delta.replaceChildren();
        invalidate(reason);
      }
    }
  }
  incoming.onchange = () => {
    result = queue.find(i => i.snapshot === incoming.value);
    describeResult($("#new-result"), result);
    existing.replaceChildren();
    for (const idea of ideas.filter(i => i.project_id === result.project_id)) {
      existing.add(new Option(`${labels[state(idea)]} · ${resolved(idea) ? "Gap resolved · " : ""}${caption(idea).title}`, idea.id));
    }
    compare();
  };
  existing.onchange = compare;
  async function confirm(body) {
    ++generation;
    dialog.inert = true;
    try {
      const { id } = await submit(body);
      ({ projects, ideas, pending } = await request());
      const idea = ideas.find(i => i.id === id);
      dialog.close();
      showUpdated(idea);
      notify(body.action === "separate" ? "Added as a separate idea." :
        body.advance ? "Evidence updated. Decision unchanged." : "Linked without changing the evidence or date.");
    } catch (reason) {
      dialog.inert = false;
      invalidate(reason);
    }
  }
  separate.onclick = () => confirm({ action: "separate" });
  link.onclick = () => confirm({ action: "same", ...match, advance: false });
  advance.onclick = () => confirm({ action: "same", ...match, advance: true });
  $("#later").onclick = () => dialog.close();
  dialog.oncancel = event => { if (dialog.inert) event.preventDefault(); };
  dialog.onclose = () => dialog.remove();
  incoming.onchange();
  dialog.showModal();
}

function origin(node, idea) {
  const project = projectFor(idea);
  node.querySelector(".origin").dataset.color = projects.indexOf(project) % 3;
  node.querySelector("use").setAttribute("href", project ? "#layers" : "#spark");
  node.querySelector(".project").textContent = project?.name ?? "New project";
  node.querySelector(".reports").textContent = project ? project.github ? "GitHub" : "Local folder" : "Discover";
}

function rowFor(idea, index) {
  const row = $("#row").content.firstElementChild.cloneNode(true);
  row.dataset.id = idea.id;
  origin(row, idea);
  const { title, observation } = caption(idea);
  row.querySelector("strong").textContent = title;
  row.querySelector(".observation").textContent = observation;
  row.querySelector(".accent").hidden = state(idea) !== "saved";
  const date = tab === "resolved" ? idea.checks[0].checked : view === "library" ? idea.history[0].decided_at : idea.recorded_at;
  const time = row.querySelector("time");
  time.textContent = date?.slice(0, 10) ?? "";
  time.title = date ? `${date} UTC` : "";
  row.onclick = () => {
    notice.hidden = true;
    openIdea(index);
  };
  return row;
}

function evidence(idea) {
  const { analysis, recommendation, github, recorded_at } = idea;
  const reports = $("#reports"), comparison = $("#alternative div"), record = $("#record");
  reports.replaceChildren();
  comparison.replaceChildren();
  record.replaceChildren();
  if (analysis) {
    const { reviewed, assessment, reply, current, received, assessed } = analysis;
    reports.append(element("p", `${reviewed.selection.topic} · ${current ? "Reviewed reports" : "Earlier evidence, not a fresh analysis"}`));
    for (const report of reviewed.reports) {
      const item = element("div", "");
      const heading = element("h4", `${report.id.startsWith("hn:") ? "Ask HN" : "GitHub issue"} · ${report.id}`);
      const date = element("time", report.published.slice(0, 10));
      date.title = report.published;
      heading.append(date);
      item.append(heading);
      const quote = reply.reports.find(c => c.id === report.id)?.quote;
      if (quote) item.append(element("p", `“${quote}”`));
      const original = element("details", "");
      original.append(element("summary", report.title), element("p", report.excerpt), element("p", report.url));
      item.append(original);
      reports.append(item);
    }
    $("#alternative h4").textContent = reply.alternative;
    $("#alternative p").textContent = reply.existing_capability;
    comparison.append(element("h4", `Comparison · ${reply.comparison.id}`), element("p", `“${reply.comparison.quote}”`),
      element("h4", `Your check · ${assessed} UTC`), element("p", assessment.source), element("p", assessment.observation));
    record.append(element("p", `Ask HN checked: ${reviewed.ask_checked}`),
      element("p", `GitHub checked: ${reviewed.github_checked}`), element("p", `Agent reply: ${received} UTC`));
  } else {
    for (const report of recommendation.reports) {
      const item = element("div", "");
      item.append(element("h4", `Approved observation · ${report.id}`), element("p", report.text));
      reports.append(item);
    }
    if (github) reports.append(element("code", `${github.repository} (ID ${github.repository_id}) · ${github.commit}`));
    $("#alternative h4").textContent = recommendation.alternative.id;
    $("#alternative p").textContent = recommendation.alternative.text;
    if (recorded_at) record.append(element("p", `Recorded: ${recorded_at} UTC`));
    record.append(element("p", `Project ID: ${idea.project_id}`));
  }
  record.append(element("p", `Idea ID: ${idea.id} · Revision ${idea.revision}`));
  $("#updates").hidden = !idea.notes.length && !idea.updates?.length;
  const updates = $("#updates div");
  updates.replaceChildren();
  for (const [index, update] of (idea.updates ?? []).entries()) {
    const entry = element("details", "");
    entry.open = index === 0;
    entry.append(element("summary", `Revision ${update.revision} · ${update.date} UTC`), ...changeLines(update));
    updates.append(entry);
  }
  updates.append(...idea.notes.flatMap(note => [
    element("h4", `Unverified agent report · ${note.received} UTC`),
    element("p", note.observation),
    element("small", `Source reported: ${note.source}`),
    element("small", `Local MCP · Bridge PID ${note.bridge_pid} · Revision ${note.revision}`),
  ]));
  if (reviews) {
    $("#codex").onclick = () => share(idea, "evidence");
    $("#cli").onclick = () => share(idea, "idea");
  }
  $("#decisions div").replaceChildren(...idea.history.map(d =>
    element("p", `${labels[d.state]} · ${d.decided_at ? `${d.decided_at} UTC` : "Original bookmark setting"}`)));
  $("#decisions").hidden = !idea.history.length;
}

function openIdea(index) {
  const idea = visible[index];
  if (!idea) return;
  selected?.setAttribute("aria-expanded", "false");
  selected = list.children[index];
  selected.setAttribute("aria-expanded", "true");
  selected.scrollIntoView({ block: "nearest" });
  const { title, proposal, observation, gap } = caption(idea);
  origin(panel, idea);
  $("#kind").textContent = `${idea.analysis ? "Discover idea" : "Recommendation"} · ${labels[state(idea)]}${resolved(idea) ? " · Gap resolved" : ""}`;
  $("#open-project").hidden = !idea.project_id || view === idea.project_id;
  $("#open-project").onclick = () => navigate(idea.project_id, "all", idea.id);
  $("#title").textContent = title;
  $("#proposal").textContent = proposal;
  $("#trigger").textContent = `${idea.analysis ? "Agent’s interpretation" : "Agent claim, not verified"} · ${observation}`;
  $("#gap").textContent = gap;
  $("#gap-title").textContent = resolved(idea) ? "Original gap · Resolved upstream" : "What’s missing";
  $("#checks").replaceChildren(...idea.checks.map(check =>
    element("p", `${check.source ? `Fix confirmed: ${check.source}` : "Gap reopened"} · Revision ${check.revision} · ${check.checked} UTC`)));
  $("#gap-review").open = false;
  $("#gap-review summary").textContent = resolved(idea) ? "Recheck this gap" : "Check an upstream fix";
  $("#gap-review label").hidden = resolved(idea);
  $("#fix-source").value = "";
  $("#check-gap").textContent = resolved(idea) ? "Gap is open again" : "Confirm gap resolved";
  $("#check-gap").onclick = () => checkGap(idea);
  evidence(idea);
  $("article").scrollTop = 0;
  const saved = state(idea) === "saved";
  $("#save span").textContent = saved ? "Unsave" : "Save idea";
  $("#save").classList.toggle("bookmarked", saved);
  $("#save").onclick = () => decide(idea, saved ? "unsave" : "save");
  for (const action of ["dismiss", "implement", "restore"]) {
    $(`#${action}`).onclick = () => decide(idea, action);
  }
  $("#save").hidden = $("#dismiss").hidden = $("#implement").hidden = !active(idea);
  $("#restore").hidden = active(idea);
  $("#prev").disabled = index === 0;
  $("#next").disabled = index === visible.length - 1;
  $("#prev").onclick = () => openIdea(index - 1);
  $("#next").onclick = () => openIdea(index + 1);
  if (!panel.open) {
    if (compact.matches) panel.showModal();
    else panel.open = true;
  }
}

function closeIdea() {
  panel.close();
  document.body.append(notice);
  selected?.setAttribute("aria-expanded", "false");
  selected = null;
}

function projectButton(project, shortcut) {
  const button = element("button", "");
  button.title = `${project.name} · ${project.id}`;
  button.setAttribute("aria-label", project.name);
  button.setAttribute("aria-pressed", view === project.id);
  button.dataset.color = projects.indexOf(project) % 3;
  button.append($("#row").content.querySelector(".origin svg").cloneNode(true), element("span", project.name));
  button.querySelector("use").setAttribute("href", "#layers");
  if (!shortcut) {
    const count = ideas.filter(i => i.project_id === project.id && eligible(i)).length;
    button.append(element("small", `${project.github ? "GitHub" : "Local folder"} · ${project.id}`),
      element("span", `${count} active`));
  }
  button.onclick = () => navigate(project.id);
  return button;
}

function render(id) {
  const project = projects.find(p => p.id === view);
  const queue = pending.filter(item => !project || item.project_id === project.id);
  $("#pending").hidden = !queue.length;
  $("#pending").textContent = `Review updates (${queue.length})`;
  $("#pending").onclick = () => matchResults(queue);
  $("h1").textContent = project?.name ?? $(`#${view}`).title;
  document.title = `${$("h1").textContent} | NeedHound`;
  for (const button of document.querySelectorAll("nav > button[id]:not(#settings)")) {
    button.setAttribute("aria-pressed", button.id === view);
  }
  for (const button of document.querySelectorAll("#linked ~ button:not(#settings)")) button.remove();
  $("#linked").hidden = !projects.length;
  $("#linked").after(...projects.map(p => projectButton(p, true)));
  $("#start").hidden = true;
  $("#tabs").replaceChildren();
  $("#status").textContent = "";
  if (view === "projects") {
    closeIdea();
    $("#tabs").textContent = "Linked projects";
    $("#count").textContent = projects.length;
    list.replaceChildren(...projects.map(p => projectButton(p, false)));
    $("#start").hidden = !!projects.length;
    return;
  }
  const tabs = view === "library" ? { saved: "Saved", dismissed: "Dismissed", implemented: "Implemented", resolved: "Resolved" } :
    project ? { all: "Recommendations", saved: "Saved" } :
    { all: "All ideas", projects: "For my projects", discover: "New projects" };
  for (const [key, label] of Object.entries(tabs)) {
    const button = element("button", label);
    button.setAttribute("aria-pressed", key === tab);
    button.onclick = () => navigate(view, key);
    $("#tabs").append(button);
  }
  visible = ideas.filter(idea => {
    if (view === "library") return tab === "resolved" ? resolved(idea) : state(idea) === tab;
    if (!eligible(idea)) return false;
    if (project) return idea.project_id === project.id && (tab === "all" || state(idea) === "saved");
    return tab === "all" || (tab === "discover" ? idea.analysis : idea.project_id);
  });
  if (view === "library") {
    const date = idea => tab === "resolved" ? idea.checks[0].checked : idea.history[0].decided_at ?? "";
    visible.sort((a, b) => date(b).localeCompare(date(a)));
  }
  const n = visible.length;
  $("#count").textContent = `${n} idea${n === 1 ? "" : "s"}`;
  list.replaceChildren(...visible.map(rowFor));
  if (!n) {
    $("#status").textContent = view === "library" ? `No ${tab} ideas.` :
      tab === "saved" ? "No saved ideas for this project." :
      ideas.some(i => !eligible(i) && (!project || i.project_id === view)) ?
        "No active ideas here. Check Dismissed, Implemented and Resolved in Library." : "No recommendations here yet.";
    $("#start").hidden = view === "library" || tab === "saved" || ideas.some(i => !project || i.project_id === view);
  }
  const index = visible.findIndex(i => i.id === id);
  if (index >= 0) openIdea(index);
  else if (!id && n && !compact.matches) openIdea(0);
  else closeIdea();
}

function notify(message, undo) {
  (panel.matches(":modal") ? panel : document.body).append(notice);
  $("#notice span").textContent = message;
  $("#undo").hidden = !undo;
  $("#undo").onclick = undo ?? null;
  notice.hidden = false;
}

function busy(value) {
  for (const node of document.querySelectorAll("nav, main, #details header, #details footer, #open-project, #gap-review, #undo, .evidence-title")) {
    node.inert = value;
  }
}

const sharing = "/agent/share";

function blockSharing() {
  $("#codex").hidden = $("#cli").hidden = true;
  $("#sharing-blocked").hidden = false;
}

if (reviews) {
  settings("/api/library/agent", "library", { blocked: blockSharing });
} else {
  $("#codex").remove();
  $("#cli").remove();
  if (browsing) {
    const folder = element("button", "Review folder");
    folder.onclick = () => $("#public-folder").click();
    const github = element("button", "Review GitHub");
    const discover = element("button", "Discover reports");
    github.onclick = () => $("#public-github").click();
    discover.onclick = () => $("#public-discover").click();
    const actions = element("div", "");
    actions.append(folder, github, discover);
    $("#start").replaceChildren(
      element("h3", "Your offline library"),
      element("p", "Review a local folder, check a public repository or look for reports about a problem. You approve each read first."),
      actions,
      element("p", "Home shows recorded recommendations and supported ideas. A file summary or a public lead stays separate."),
    );
  } else $("#start").replaceChildren(
    element("h3", "Your offline library"),
    element("p", "Home shows recommendations from past reviews. Save an idea to find it in Library, or check Activity for earlier reads and analyses."),
    element("p", "This window doesn’t scan folders, contact sources, run schedules or share with agents. Open the background app to review public sources."),
  );
}

async function share(idea, recipient) {
  busy(true);
  notice.hidden = true;
  try {
    const target = targetFor(idea);
    const { offer, context } = await request(sharing, { target, recipient }, "POST");
    review(offer, context);
  } catch (error) {
    if (error.message === "423") blockSharing();
    else notify("Could not start sharing. Check Settings for another review or refresh the idea.");
  } finally {
    busy(false);
  }
}

function review(offer, context) {
  document.body.append($("#sharing").content.cloneNode(true));
  const dialog = $("#review"), back = $("#back"), release = $("#release"), allow = $("#allow-return");
  const { channel, recipient } = offer;
  const agent = recipient === "evidence";
  const name = agent ? "Codex" : "CLI";
  let timer, generation = 0;
  $("#destination").textContent = `Share one idea with ${name}`;
  $("#privacy").textContent = agent ?
    "Includes your current decision. Codex may retain this text or send it to a provider. Charges are unknown. Closing this tab does not revoke access." :
    "One print of this idea, including your decision. Use a private terminal. No updates allowed.";
  $("#packet pre").textContent = JSON.stringify(context, null, 2);
  $("#instructions").textContent = agent ?
    "Run in an empty folder. Verify the bridge PID and its Codex parent before sharing." :
    "Run this command and verify its PID before sharing.";
  $("#command").textContent = agent ?
    `codex -c 'mcp_servers.needhound={command="needhound",args=["mcp","--evidence","${channel}"]}'` :
    `needhound idea ${channel}`;
  release.textContent = agent ? "Allow read for 5 minutes" : "Release to CLI";

  function show(status) {
    offer = status;
    const { pid, ended, released, returning, result } = status;
    $("#connection").textContent = ended ? "Connection ended" : pid ?
      `${agent ? "Local MCP" : "CLI"} · PID ${pid}${released ? ` · ${timeLeft(status)}` : ""}` : "Waiting for a connection";
    release.hidden = status.stale || ended || released;
    release.disabled = !pid;
    allow.hidden = !agent || status.stale || !released || ended || returning;
    allow.disabled = false;
    back.textContent = ended ? "Done" : released ? "Revoke access" : "Cancel";
    $("#terms").textContent = status.stale ? "Review out of date. End this connection and refresh the idea." :
      result ? (result.inserted ? "Note recorded. Your decision is unchanged." :
      "Already recorded. No changes.") :
      ended ? "Connection ended." :
      returning ? "One note allowed. Ask Codex to call read_context again for a review ID, then add_evidence." :
      released && agent ? "Read only. You can also let this connection add one unverified note before the same deadline. It cannot change your decision." :
      released ? "Waiting for delivery." : "Nothing shared yet.";
    if (!ended) timer = setTimeout(poll, 500);
  }

  function failed() {
    release.disabled = allow.disabled = true;
    $("#share-error").textContent = "Could not confirm access. Reload to check or stop the service in your terminal.";
  }

  async function poll() {
    const current = generation;
    try {
      const status = await request(sharing);
      if (current !== generation) return;
      if (status?.channel === channel) show(status);
      else finish();
    } catch {
      if (current === generation) failed();
    }
  }

  function finish() {
    clearTimeout(timer);
    dialog.close();
    dialog.remove();
    $("#refresh").click();
  }

  async function act(action) {
    const current = ++generation;
    release.disabled = allow.disabled = true;
    clearTimeout(timer);
    try {
      if (action === "end") {
        back.disabled = true;
        await request(sharing, { channel }, "DELETE");
        finish();
      } else {
        const approval = { channel, recipient, pid: offer.pid, context };
        const status = await request(action === "read" ? sharing : "/agent/return", approval);
        if (current === generation) show(status);
      }
    } catch (error) {
      if (current !== generation) return;
      if (action === "end" && ["409", "410"].includes(error.message)) return finish();
      back.disabled = false;
      failed();
    }
  }
  back.onclick = () => act("end");
  dialog.oncancel = event => { event.preventDefault(); back.click(); };
  release.onclick = () => act("read");
  allow.onclick = () => act("note");
  show(offer);
  dialog.showModal();
}

async function checkGap(idea) {
  const source = resolved(idea) ? null : $("#fix-source").value.trim();
  if (source === "" || (source && new TextEncoder().encode(source).length > 160)) {
    notify("Enter a source label of up to 160 UTF-8 bytes.");
    return;
  }
  busy(true);
  try {
    await request("/check-gap", { target: targetFor(idea), version: idea.checks[0]?.version ?? 0, source }, "POST");
    ({ projects, ideas, pending } = await request());
    showUpdated(ideas.find(i => i.id === idea.id));
    notify("Gap check recorded. Decision unchanged.");
  } catch {
    notify("Could not confirm the check. Refresh and verify your source.");
  } finally {
    busy(false);
  }
}

async function decide(idea, action) {
  busy(true);
  const version = idea.history[0]?.version ?? 0;
  try {
    await request(`/${encodeURIComponent(idea.id)}`, { action, revision: idea.revision, version });
    ({ projects, ideas, pending } = await request());
    const updated = ideas.find(i => i.id === idea.id);
    render(idea.id);
    if (updated.history[0].version !== version + 1) {
      notify("Another decision was recorded. Showing the latest state.");
      return;
    }
    notify(`${labels[state(updated)]} · ${caption(updated).title}`,
      action === "undo" ? null : () => decide(updated, "undo"));
  } catch (error) {
    notify(error.message === "409" ? "Idea changed. Refresh before deciding again." : "Could not confirm the change. Refresh the library.");
  } finally {
    busy(false);
  }
}

function navigate(target, filter = "all", id) {
  closeIdea();
  view = target;
  tab = filter;
  notice.hidden = true;
  $("main").scrollTop = 0;
  render(id);
}

function sidebar(expanded) {
  $("nav").classList.toggle("rail", !expanded);
  $("#toggle").setAttribute("aria-expanded", expanded);
}

sidebar(!compact.matches);
$("#toggle").onclick = () => sidebar($("nav").classList.contains("rail"));
compact.onchange = () => {
  sidebar(!compact.matches);
  closeIdea();
  render();
};
$("#close").onclick = () => {
  const row = selected;
  closeIdea();
  row?.focus();
};
document.onkeydown = event => {
  if (event.key === "Escape" && panel.open && !$("#review") && !$("#match") && !$("#activity-log") && !$("#access")) {
    event.preventDefault();
    $("#close").click();
  }
};
panel.onclick = event => {
  if (event.target === panel && event.clientX < panel.getBoundingClientRect().left) $("#close").click();
};
$("#home").onclick = () => navigate("home");
$("#activity").onclick = activity;
$("#projects").onclick = () => navigate("projects");
$("#library").onclick = () => navigate("library", "saved");
$("#refresh").onclick = async () => {
  busy(true);
  try {
    ({ projects, ideas, pending } = await request());
    notice.hidden = true;
    render(selected?.dataset.id);
  } catch {
    notify("Could not load the library. Open the address in your terminal again.");
  } finally {
    busy(false);
  }
};
await $("#refresh").onclick();
if (reviews) request(sharing).then(offer => {
  if (offer && !$("dialog:modal")) $("#settings").click();
}).catch(error => {
  if (error.message === "423") blockSharing();
  else notify("Could not check sharing. Stop the service to end any active access.");
});
