const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const panel = $("#details");
const list = $("#ideas");
const notice = $("#notice");
const labels = { active: "Active", saved: "Saved", dismissed: "Dismissed", implemented: "Implemented" };
let projects = [], ideas = [], visible = [];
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

function caption(idea) {
  const summary = idea.recommendation?.summary;
  const reply = idea.analysis?.reply;
  return summary ?? { title: reply.title, observation: reply.need, proposal: reply.proposal, gap: reply.gap };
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
  const date = view === "library" ? idea.history[0].decided_at : idea.recorded_at;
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
  record.append(element("p", `Idea ID: ${idea.id}`));
  $("#updates").hidden = !idea.notes.length;
  $("#updates div").replaceChildren(...idea.notes.flatMap(note => [
    element("h4", `Unverified agent report · ${note.received} UTC`),
    element("p", note.observation),
    element("small", `Source reported: ${note.source}`),
    element("small", `Local MCP · Bridge PID ${note.bridge_pid} · Revision ${note.revision}`),
  ]));
  $("#codex").onclick = () => share(idea, "evidence");
  $("#cli").onclick = () => share(idea, "idea");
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
  $("#kind").textContent = `${idea.analysis ? "Discover idea" : "Recommendation"} · ${labels[state(idea)]}`;
  $("#open-project").hidden = !idea.project_id || view === idea.project_id;
  $("#open-project").onclick = () => navigate(idea.project_id, "all", idea.id);
  $("#title").textContent = title;
  $("#proposal").textContent = proposal;
  $("#trigger").textContent = `${idea.analysis ? "Agent’s interpretation" : "Agent claim, not verified"} · ${observation}`;
  $("#gap").textContent = gap;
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
    const count = ideas.filter(i => i.project_id === project.id && active(i)).length;
    button.append(element("small", `${project.github ? "GitHub" : "Local folder"} · ${project.id}`),
      element("span", `${count} active`));
  }
  button.onclick = () => navigate(project.id);
  return button;
}

function render(id) {
  const project = projects.find(p => p.id === view);
  $("h1").textContent = project?.name ?? $(`#${view}`).title;
  document.title = `${$("h1").textContent} | NeedHound`;
  for (const button of document.querySelectorAll("nav > button[id]")) {
    button.setAttribute("aria-pressed", button.id === view);
  }
  for (const button of document.querySelectorAll("#linked ~ button")) button.remove();
  $("#linked").hidden = !projects.length;
  $("nav").append(...projects.map(p => projectButton(p, true)));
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
  const tabs = view === "library" ? { saved: "Saved", dismissed: "Dismissed", implemented: "Implemented" } :
    project ? { all: "Recommendations", saved: "Saved" } :
    { all: "All ideas", projects: "For my projects", discover: "New projects" };
  for (const [key, label] of Object.entries(tabs)) {
    const button = element("button", label);
    button.setAttribute("aria-pressed", key === tab);
    button.onclick = () => navigate(view, key);
    $("#tabs").append(button);
  }
  visible = ideas.filter(idea => {
    if (view === "library") return state(idea) === tab;
    if (!active(idea)) return false;
    if (project) return idea.project_id === project.id && (tab === "all" || state(idea) === "saved");
    return tab === "all" || (tab === "discover" ? idea.analysis : idea.project_id);
  });
  if (view === "library") {
    visible.sort((a, b) => (b.history[0].decided_at ?? "").localeCompare(a.history[0].decided_at ?? ""));
  }
  const n = visible.length;
  $("#count").textContent = `${n} idea${n === 1 ? "" : "s"}`;
  list.replaceChildren(...visible.map(rowFor));
  if (!n) {
    $("#status").textContent = view === "library" ? `No ${tab} ideas.` :
      tab === "saved" ? "No saved ideas for this project." :
      ideas.some(i => !active(i) && (!project || i.project_id === view)) ?
        "No active ideas here. Check Dismissed and Implemented in Library." : "No recommendations here yet.";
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
  for (const node of document.querySelectorAll("nav, main, #details header, #details footer, #open-project, #undo, .evidence-title")) {
    node.inert = value;
  }
}

const sharing = "/agent/share";

async function share(idea, recipient) {
  busy(true);
  notice.hidden = true;
  try {
    const target = {
      idea_id: idea.id, revision: idea.revision, project_id: idea.project_id,
      decision_version: idea.history[0]?.version ?? 0,
    };
    const { offer, context } = await request(sharing, { target, recipient }, "POST");
    review(offer, context);
  } catch {
    notify("Could not start sharing. Reload to check for an existing connection or a changed idea.");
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
  $("#destination").textContent = context ? `Share one idea with ${name}` : `Existing ${name} connection`;
  $("#privacy").textContent = agent ?
    "Includes your current decision. Codex may retain this text or send it to a provider. Charges are unknown. Closing this tab does not revoke access." :
    "One print of this idea, including your decision. Use a private terminal. No updates allowed.";
  $("#packet").hidden = !context;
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
    $("#connection").textContent = pid ? `${name} bridge · PID ${pid}` : "Waiting for a connection";
    release.hidden = !context || ended || released;
    release.disabled = !pid;
    allow.hidden = !agent || !context || !released || ended || returning;
    allow.disabled = false;
    back.textContent = ended ? "Done" : released ? "Revoke access" : "Cancel";
    $("#terms").textContent = result ? (result.inserted ? "Note recorded. Your decision is unchanged." :
      "Already recorded. No changes.") :
      ended ? "Connection ended." :
      !context ? "End this connection before starting a new review." :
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

async function decide(idea, action) {
  busy(true);
  const version = idea.history[0]?.version ?? 0;
  try {
    await request(`/${encodeURIComponent(idea.id)}`, { action, revision: idea.revision, version });
    ({ projects, ideas } = await request());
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
  if (event.key === "Escape" && panel.open && !$("#review")) {
    event.preventDefault();
    $("#close").click();
  }
};
panel.onclick = event => {
  if (event.target === panel && event.clientX < panel.getBoundingClientRect().left) $("#close").click();
};
$("#home").onclick = () => navigate("home");
$("#projects").onclick = () => navigate("projects");
$("#library").onclick = () => navigate("library", "saved");
$("#refresh").onclick = async () => {
  busy(true);
  try {
    ({ projects, ideas } = await request());
    notice.hidden = true;
    render(selected?.dataset.id);
  } catch {
    notify("Could not load the library. Open the address in your terminal again.");
  } finally {
    busy(false);
  }
};
$("#refresh").click();
request(sharing).then(offer => {
  if (offer && !$("#review")) review(offer);
}).catch(() => notify("Could not check sharing. Stop the service to end any active access."));
