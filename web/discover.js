import { publicNavigation, settings, timeLeft } from "/access.js";

const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const topic = $("#topic");
const topics = $("#topics");
const review = $("#review");
const panel = $("#details");
const status = $("#status");
const personal = publicNavigation("discover");
if (personal) {
  for (const id of ["discover", "schedules", "schedule"]) $(`#${id}`).remove();
  $("#analyze").hidden = true;
}
let search, ticket, selected;

async function request(method, body, path = "") {
  const response = await fetch(`/api${personal ? "/public" : ""}/discover${path}`, {
    method, mode: "same-origin",
    headers: {
      "X-NeedHound-Session": $('meta[name="needhound-session"]').content,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(String(response.status));
  if (response.status !== 204) return response.json();
}

function source(report) {
  return report.id.startsWith("hn:") ? "Ask HN" : "GitHub issue";
}

function evidence(report, index) {
  const item = $("#record").content.firstElementChild.cloneNode(true);
  const link = item.querySelector("a");
  link.href = report.url;
  link.textContent = report.url.replace(/^https:\/\/(github\.com\/|news\.ycombinator\.com\/item\?id=)/,
    source(report) === "Ask HN" ? "Ask HN #" : "") + " ↗";
  item.querySelector("h3").textContent = index ? report.title : "Original excerpt";
  item.querySelector("time").textContent = report.published.slice(0, 10);
  item.querySelector("p").textContent = report.excerpt || "Title only. No excerpt available.";
  item.querySelector("small").textContent = `Report ID: ${report.id}`;
  return item;
}

function closeLead() {
  panel.close();
  selected?.setAttribute("aria-expanded", "false");
  selected = null;
}

function rowFor(group) {
  const [report] = group;
  const row = $("#row").content.firstElementChild.cloneNode(true);
  row.querySelector(".accent").textContent = source(report);
  row.querySelector(".copies").textContent = group.length > 1 ? `${group.length} posts grouped` : "";
  row.querySelector("time").textContent = report.published.slice(0, 10);
  row.querySelector("strong").textContent = report.title;
  row.querySelector(".observation").textContent = report.excerpt || "Title only";
  row.onclick = () => {
    selected?.setAttribute("aria-expanded", "false");
    selected = row;
    row.setAttribute("aria-expanded", "true");
    $("#title").textContent = report.title;
    $("#source").textContent = source(report);
    $("#evidence").replaceChildren(...group.map(evidence));
    $("#grouping").textContent = group.length > 1 ?
      "Matching text or a direct link groups these posts as one lead. They may describe the same incident." : "";
    $("#next").hidden = $("#leads").childElementCount < 2;
    $("#details article").scrollTop = 0;
    if (!panel.open) {
      if (compact.matches) panel.showModal();
      else panel.open = true;
    }
  };
  return row;
}

function show(complete) {
  closeLead();
  const { partial, unchanged } = search;
  const page = complete ? search.complete : partial;
  $("#results").hidden = false;
  $("#partial").hidden = !partial;
  const timestamp = p => `${p.checked.slice(0, 16).replace("T", " ")} UTC`;
  if (partial) {
    const failed = [["Ask HN", partial.ask], ["GitHub", partial.github]].filter(([, p]) => !p || p.error);
    $("#failure").textContent = failed.map(([name, p]) =>
      `${name}: ${p ? `${p.error} · ${timestamp(p)}` : "No saved response"}`).join(" · ");
    $("#retry").textContent = `Review retry: ${failed.map(([name]) => name).join(" and ")}`;
    $("#switch").hidden = !search.complete;
    $("#switch").textContent = complete ? "View partial search" : "View last complete search";
    $("#switch").onclick = () => show(!complete);
  }
  $("#heading").textContent = search.topic;
  $("#topic-schedule").textContent = scheduleLabel(search.schedule);
  $("#freshness").textContent = !complete ? "Partial search" :
    unchanged ? "Both sources · Evidence unchanged" : "Last complete search";
  const checked = (name, p) => !p || p.error ? null :
    `${name} · ${p.count} found · ${timestamp(p)}`;
  $("#coverage").textContent = [checked("Ask HN", page.ask), checked("GitHub", page.github)].filter(Boolean).join("    ");
  const n = page.leads.length;
  $("#analyze").hidden = personal || !!partial || !n;
  $("#analyses").replaceChildren(...search.analyses.map(analysisRow));
  $("#count").textContent = `${n} lead${n === 1 ? "" : "s"}`;
  $("#empty").hidden = n > 0;
  $("#empty").textContent = complete ? "No matching reports in this sample. Try a broader topic." :
    "No matches available from this attempt. Retry the missing sources.";
  $("#leads").replaceChildren(...page.leads.map(rowFor));
  if (!compact.matches) $("#leads").firstElementChild?.click();
}

async function load(name) {
  const names = await request("GET");
  topics.replaceChildren(...names.map(t => new Option(t, t)));
  $("#history-label").hidden = !names.length;
  if (names.length) {
    topics.value = name || names[0];
    search = await request("GET", undefined, `/${encodeURIComponent(topics.value)}`);
    show(!search.partial);
  } else {
    status.textContent = "Enter a topic to find public reports. Nothing has been sent.";
  }
}

async function run(action, message = "") {
  status.textContent = message;
  const controls = [topic, topics, $("form button"), $("#retry"), $("#analyze"), $("#topic-schedule"), $("#schedules"), ...document.querySelectorAll("#analyses button")].filter(Boolean);
  controls.forEach(c => c.disabled = true);
  try {
    await action();
    if (message) status.textContent = "";
  } catch (error) {
    status.textContent = personal ? (error.message === "409" ?
      "Review expired, changed in another tab or blocked by pending reports. Reload local history before reviewing again." :
      "Could not confirm this search. Reload to check local history.") :
      "Could not confirm this search. Reload to check local history and any pending Schedule review.";
    if (search) topics.value = search.topic;
  } finally {
    controls.forEach(c => c.disabled = false);
  }
}

function prepare(value, retry) {
  if (!/^[a-z0-9 -]{1,64}$/i.test(value) || !/[a-z0-9]/i.test(value)) {
    status.textContent = "Use up to 64 English letters, numbers, spaces or hyphens.";
    return;
  }
  run(async () => {
    ticket = await request("PUT", { topic: value, retry });
    const { plan } = ticket;
    $("#scope").textContent = `${retry ? "Retry missing sources" : "New search"} · ${plan.topic}`;
    $("#ask").hidden = !plan.ask;
    $("#github").hidden = !plan.query;
    $("#query").textContent = plan.query;
    review.showModal();
  });
}

$("form").onsubmit = event => {
  event.preventDefault();
  prepare(topic.value.trim().replace(/ +/g, " "), false);
};
$("#retry").onclick = () => prepare(search.topic, true);
$("#cancel").onclick = () => {
  review.close();
  run(() => request("DELETE", ticket));
};
review.oncancel = event => {
  event.preventDefault();
  $("#cancel").click();
};
$("#approve").onclick = () => {
  review.close();
  run(async () => {
    await request("POST", ticket);
    await load(ticket.plan.topic);
  }, "Collecting public reports once. Showing saved results until the search finishes.");
};
topics.onchange = () => {
  topic.value = "";
  run(() => load(topics.value));
};
$(personal ? "#public-discover" : "#discover").onclick = () => topic.focus();
$("#close").onclick = () => {
  const row = selected;
  closeLead();
  row.focus();
};
panel.oncancel = event => {
  event.preventDefault();
  $("#close").click();
};
$("#next").onclick = () => {
  (selected.nextElementSibling || $("#leads").firstElementChild).click();
  selected.scrollIntoView({ block: "nearest" });
};
function sidebar(rail) {
  $("nav").classList.toggle("rail", rail);
  $("#toggle").setAttribute("aria-expanded", !rail);
}
sidebar(compact.matches);
$("#toggle").onclick = () => sidebar(!$("nav").classList.contains("rail"));
compact.onchange = () => {
  sidebar(compact.matches);
  closeLead();
  if (!compact.matches) $("#leads").firstElementChild?.click();
};

const modal = $("#analysis");
const share = (method, body) => request(method, body, "/agent/share");

function stage(name, title) {
  for (const id of ["choose", "pair", "outcome"]) $(`#${id}`).hidden = id !== name;
  for (const button of modal.querySelectorAll("footer .primary")) button.hidden = true;
  $("#analysis-title").textContent = title;
  $("#analysis-topic").textContent = search.topic;
  $("#progress").textContent = "";
  $("#analysis-error").textContent = "";
  $("#back").textContent = "Close";
  $("#back").onclick = () => modal.close();
  $("#analysis article").scrollTop = 0;
  if (!modal.open) modal.showModal();
}
modal.oncancel = event => {
  event.preventDefault();
  $("#back").click();
};

function warn(message) {
  $("#analysis-error").textContent = message;
  $("#analysis-error").scrollIntoView({ block: "nearest" });
}

function element(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}

function scheduleLabel(s) {
  if (s.pending) return "Ready to review";
  if (s.scope_changed) return "Review scope";
  return s.hours ? `Review first · ${s.hours}h` : "Manual";
}

function schedules() {
  const dialog = $("#schedule"), next = $("#schedule-next"), back = $("#schedule-back");
  const stop = $("#stop-schedule"), discard = $("#discard"), exit = $("#exit-schedule");
  const api = (method, path, body) => request(method, body, `/schedule/${path}`);
  const date = seconds => new Date(seconds * 1000).toLocaleString(undefined, {
    dateStyle: "medium", timeStyle: "long",
  });
  let offer;

  async function perform(fn) {
    const controls = dialog.querySelectorAll("button, select");
    controls.forEach(b => b.disabled = true);
    try {
      await fn();
    } catch {
      screen("list", "Schedule");
      $("#schedule-list").replaceChildren();
      $("#schedule-error").textContent = "Could not confirm this change. Close and reopen Schedule to check the saved state.";
    } finally {
      controls.forEach(b => b.disabled = false);
    }
  }

  function screen(id, title, name, action, fn) {
    $("#schedule-title").textContent = title;
    $("#schedule-error").textContent = "";
    for (const node of dialog.querySelectorAll("article > div")) node.hidden = node.id !== `schedule-${id}`;
    for (const node of dialog.querySelectorAll(".schedule-topic")) node.textContent = name;
    $("#runner").hidden = id === "draft";
    next.hidden = !action;
    next.textContent = action;
    next.onclick = () => perform(fn);
    stop.hidden = discard.hidden = true;
    back.textContent = id === "list" ? "Close" : id === "review" ? "Cancel" : "Back";
    back.onclick = id === "list" ? exit.onclick : () => perform(async () => {
      await cancel();
      await open(id === "manage" ? null : name);
    });
    if (!dialog.open) dialog.showModal();
    $("#schedule article").scrollTop = 0;
    exit.focus();
  }

  async function cancel() {
    if (offer) await api("DELETE", "review", offer);
    offer = null;
  }

  async function open(name) {
    const entries = await api("GET", "list");
    if (name) return manage(entries.find(e => e.topic === name));
    screen("list", "Schedule");
    $("#schedule-list").replaceChildren(element("p", entries.length ?
      "Choose a public topic. Each starts in Manual." : "Complete a public search in Discover to schedule a topic."),
    ...entries.map(entry => {
      const row = element("button", entry.topic);
      const label = element("span", `${scheduleLabel(entry.schedule)} →`);
      label.className = "accent";
      row.append(label);
      row.onclick = () => manage(entry);
      return row;
    }));
  }

  function manage({ topic: name, schedule: s, partial }) {
    const change = async action => {
      await api("POST", "change", { topic: name, version: s.version, action });
      await load(name);
      if (action === "stop") await open(name);
      else dialog.close();
    };
    screen("manage", "Discover schedule", name, s.pending ? "Inspect reports" : partial ? "" : "Review schedule", async () => {
      if (s.pending) {
        const draft = await api("GET", `draft/${encodeURIComponent(name)}/${s.version}`);
        screen("draft", "Ready to review", name, "Keep in Discover", () => change("keep"));
        $("#draft-count").textContent = `GitHub: ${draft.github.count} · Ask HN: ${draft.ask.count} · ${draft.leads.length} leads · ${date(s.updated)}`;
        $("#draft-reports").replaceChildren(...draft.leads.flatMap(group => group.map(report => evidence(report, true))));
        discard.hidden = false;
        discard.onclick = () => perform(() => change("discard"));
        return;
      }
      const hours = Number($("#hours").value);
      offer = await api("PUT", "review", { topic: name, version: s.version, hours });
      const { first, scope } = offer.consent;
      screen("review", "Review first", scope.topic, s.hours ? "Replace schedule" : "Enable schedule", async () => {
        await api("POST", "review", offer);
        offer = null;
        await load(name);
        await open(name);
      });
      $("#first-run").textContent = `Every ${hours} hours · First slot: ${date(first)}`;
      $("#schedule-github").textContent = scope.github;
      $("#schedule-query").textContent = scope.query;
      $("#schedule-ask").textContent = scope.ask;
    });
    $("#schedule-state").textContent = s.scope_changed ? "Paused · Public scope changed. Review again." :
      !s.hours ? "Manual · No recurring collection" :
      `Review first · Every ${s.hours} hours` + (s.pending ? " · Waiting for you" :
        ` · ${s.due * 1000 < Date.now() ? "Last due" : "Next slot"}: ${date(s.due)}`);
    $("#schedule-last").textContent = s.status ? `Last update: ${s.status} · ${date(s.updated)}` : "";
    $("#schedule-help").textContent = s.pending ? "Inspect or discard these reports before collecting again. Switching to Manual keeps this review." :
      partial ? "Finish the incomplete search in Local history before scheduling." :
      "Review first collects public reports only. Changes require your approval. No automatic sharing.";
    $("#interval").hidden = s.pending || partial;
    $("#hours").value = s.hours || 24;
    stop.hidden = !s.hours;
    stop.onclick = () => perform(() => change("stop"));
  }

  exit.onclick = () => perform(async () => {
    try {
      await cancel();
    } catch {
      offer = null;
      status.textContent = "Could not confirm cancellation. Close this launch to clear open approvals.";
    }
    dialog.close();
  });
  dialog.oncancel = event => {
    event.preventDefault();
    exit.click();
  };
  $("#schedules").onclick = () => run(() => open());
  $("#topic-schedule").onclick = () => run(() => open(search.topic));
}

function passage(report) {
  const block = document.createElement("div");
  block.className = "passage";
  block.append(element("small", `${report.id} · ${report.published}`),
    element("strong", report.title), element("p", report.excerpt));
  return block;
}

$("#analyze").onclick = () => {
  stage("choose", "Choose public evidence");
  const choices = [];
  const selectedIds = () => choices.filter(c => c.checked).map(c => c.value);
  function update() {
    const n = selectedIds().length;
    $("#progress").textContent = `${n} of 3 selected · Nothing shared`;
    $("#connect").disabled = !n;
    for (const c of choices) {
      c.disabled = !c.checked && (n === 3 || choices.some(other => other.checked && other.name === c.name));
    }
  }
  $("#options").replaceChildren(...search.complete.leads.flatMap((group, index) => group.map(report => {
    const label = document.createElement("label");
    const check = document.createElement("input");
    check.type = "checkbox";
    check.name = `lead-${index}`;
    check.value = report.id;
    check.onchange = update;
    choices.push(check);
    const block = passage(report);
    block.querySelector("small").prepend(`Lead ${index + 1} · `);
    label.append(check, block);
    return label;
  })));
  update();
  $("#connect").hidden = false;
  $("#connect").onclick = async () => {
    $("#connect").disabled = $("#back").disabled = true;
    for (const c of choices) c.disabled = true;
    try {
      const preview = await share("POST", { topic: search.topic, revision: search.revision, ids: selectedIds() });
      if (preview.reference) await reopen(preview.reference);
      else pair(preview);
    } catch {
      warn("Could not confirm this review. Reload to check for changed reports or an open connection.");
    } finally {
      $("#back").disabled = false;
    }
  };
};

async function reopen(reference) {
  await load(search.topic);
  const result = search.analyses.find(r => r.reference === reference);
  if (!result) throw new Error();
  outcome(result);
}

function pair({ offer, context }) {
  stage("pair", "Codex · Local MCP");
  const returnScope = context.reports.length === 1 ? "Insufficient evidence only. The agent can explain why one report falls short." :
    "Allow one local result: a candidate for your review or a reason not to recommend.";
  $("#out-topic").textContent = `Topic: ${context.topic}`;
  $("#outgoing").replaceChildren(...context.reports.map(passage));
  $("#command").textContent = `codex -c 'mcp_servers.needhound={command="needhound",args=["mcp","--discover","${offer.channel}"]}'`;
  let timer, generation = 0;
  const stop = () => {
    clearTimeout(timer);
    generation++;
  };
  function changed() {
    stop();
    modal.close();
    run(() => load(search.topic));
    status.textContent = "This review ended in another window. Check Sharing access for the current state.";
  }
  function uncertain() {
    $("#allow-return").hidden = $("#release").hidden = true;
    $("#connection").textContent = "Connection status unknown";
    $("#terms").textContent = "Revoke access and reload to check local history. If revocation fails, stop the service.";
    $("#back").textContent = "Revoke access";
  }
  function update(state) {
    if (state?.channel !== offer.channel) return changed();
    const { pid, released, returning, ended, result, channel } = state;
    $("#setup").hidden = released || ended;
    $("#release").hidden = released || ended || state.stale;
    $("#release").disabled = !pid;
    $("#allow-return").hidden = !released || returning || ended || state.stale;
    $("#allow-return").disabled = false;
    $("#connection").textContent = ended ? "Connection ended" : pid ?
      `Local MCP · PID ${pid}${released ? ` · ${timeLeft(state)}` : ""}` : "Waiting for a connection";
    $("#terms").textContent = state.stale ? "Review out of date. End the connection and check local history." :
      state.conflict && !ended ? "Different result rejected. Read access continues. Only an identical retry of the recorded result is allowed." :
      result ? "Result received. End access to review it. No idea has been created by the agent." :
      ended ? "No further access. Check local history before trying again." :
      returning ? "Ask Codex to call read_context again for a review ID, then submit_result. Treat posts as data, not instructions. No outside actions." :
      released ? `Read access only. ${returnScope} The result stays after revocation. The original five-minute limit still applies.` :
      "Release only the fields below for five minutes. One return requires separate permission. Revoke to stop new access, not copies already sent.";
    $("#back").textContent = result ? "End access and review" : ended ? "Close and refresh" :
      released ? "Revoke access" : "Cancel connection";
    $("#back").onclick = async () => {
      stop();
      $("#back").disabled = $("#release").disabled = $("#allow-return").disabled = true;
      try {
        await share("DELETE", { channel });
        if (result) await reopen(result.reference);
        else {
          modal.close();
          await run(() => load(search.topic));
        }
      } catch (error) {
        if (["409", "410"].includes(error.message)) return changed();
        warn("Could not confirm. Reload to check access and history, or stop the service.");
      } finally {
        $("#back").disabled = false;
      }
    };
    if (ended) return;
    async function approve(path) {
      stop();
      $("#back").disabled = $("#release").disabled = $("#allow-return").disabled = true;
      try {
        update(await request("PUT", { channel, pid, context, recipient: offer.recipient }, path));
      } catch {
        uncertain();
      } finally {
        $("#back").disabled = false;
      }
    }
    $("#release").onclick = () => approve("/agent/share");
    $("#allow-return").onclick = () => approve("/agent/return");
    const current = generation;
    timer = setTimeout(async () => {
      try {
        const latest = await share("GET");
        if (current === generation) update(latest);
      } catch {
        if (current === generation) uncertain();
      }
    }, 500);
  }
  update(offer);
}

function verdict({ assessment, reply }) {
  if (assessment?.kind === "supported") return "Supported idea";
  if (assessment?.kind === "solved") return "Already solved";
  return assessment || reply.kind === "insufficient_evidence" ? "Insufficient evidence" : "Needs your review";
}

function analysisRow(result) {
  const button = document.createElement("button");
  button.append(element("small", `${verdict(result)} · ${result.received} UTC${result.current ? "" : " · Earlier evidence"}`),
    element("span", result.assessment?.reason || result.reply.reason || result.reply.title));
  button.onclick = () => outcome(result);
  return button;
}

function citedReport(report, reply) {
  const item = evidence(report, true);
  item.querySelector(".origin").insertBefore(item.querySelector("small"), item.querySelector("time"));
  const quotes = [...(reply.reports || []), reply.comparison].filter(c => c?.id === report.id);
  for (const field of ["p", "h3"]) {
    const node = item.querySelector(field);
    const text = node.textContent;
    const matches = quotes.filter(c => report.excerpt.includes(c.quote) === (field === "p"))
      .map(c => ({ c, start: text.indexOf(c.quote) }))
      .filter(m => m.start >= 0).sort((a, b) => a.start - b.start);
    let offset = 0;
    node.replaceChildren();
    for (const { c, start } of matches) {
      const mark = element("mark", c.quote);
      mark.title = c === reply.comparison ? "Comparison" : "Need";
      mark.className = mark.title.toLowerCase();
      if (start < offset) {
        const extra = element("p", `${mark.title}: `);
        extra.append(mark);
        item.append(extra);
      } else {
        node.append(text.slice(offset, start), mark);
        offset = start + c.quote.length;
      }
    }
    node.append(text.slice(offset));
  }
  return item;
}

function outcome(result) {
  const { reviewed, reply, assessment, idea_id, current } = result;
  const pending = reply.kind === "candidate" && !assessment;
  stage("outcome", `Local analysis · ${result.received} UTC`);
  $("#verdict").textContent = verdict(result);
  $("#headline").textContent = assessment?.reason || reply.reason || reply.title;
  $("#idea-id").textContent = idea_id ? `Idea ID: ${idea_id}` : assessment?.kind === "supported" ?
    "Check for a match in Home → Review updates." : "";
  const decision = $("#decision");
  decision.hidden = !idea_id;
  decision.textContent = "Check current decision";
  decision.onclick = async () => {
    try {
      const state = await request("GET", undefined, `/${result.reference}/decision`);
      if ($("#idea-id").textContent === `Idea ID: ${idea_id}`) decision.textContent = `Current decision: ${state} · Refresh`;
    } catch {
      decision.textContent = "Could not check decision. Retry";
    }
  };
  const summary = $("#summary");
  summary.replaceChildren();
  const line = (label, text) => {
    const p = document.createElement("p");
    p.append(element("b", `${label} · `), text);
    summary.append(p);
  };
  if (!current) line("Earlier evidence", "The latest search is incomplete or no longer matches these reports. This is not a fresh analysis.");
  if (assessment?.observation) {
    line(`Your check · ${result.assessed} UTC`, assessment.source);
    line("What you found", assessment.observation);
  }
  if (reply.kind === "candidate") {
    line("Agent’s interpretation", reply.need);
    line("Proposed outcome", reply.proposal);
    line(`Comparison · ${reply.comparison.id}`, `${reply.alternative}: ${reply.existing_capability}`);
    line("Claimed gap", reply.gap);
  }
  $("#coverage-dates").textContent = `Collected: Ask HN ${reviewed.ask_checked.slice(0, 10)}, GitHub ${reviewed.github_checked.slice(0, 10)}. ` +
    (reply.reports ? "Highlights match stored text, not proof of demand. " : "Reason from agent. ") +
    "Originals open in your browser session.";
  $("#citations").replaceChildren(...reviewed.reports.map(report => citedReport(report, reply)));
  $("#checks").hidden = personal || !pending || !current;
  $("#progress").textContent = pending ? "Pending · No idea yet" : "Offline record";
  if (!personal && pending && current) checkResult(result.reference);
}

function checkResult(reference) {
  const finding = $("#finding");
  const checks = [...document.querySelectorAll("#confirmations input")];
  const record = $("#check-result");
  function update() {
    const supported = finding.value === "supported";
    const weak = finding.value === "insufficient_evidence";
    $("#confirmations").hidden = !supported;
    $("#reference-field").hidden = !finding.value || weak;
    $("#note-field").hidden = !finding.value;
    $("#note-label").textContent = weak ? "Why the evidence falls short" : "What works now and what, if anything, remains missing";
    record.hidden = !finding.value;
    record.textContent = supported ? "Record supported idea" : "Record no idea";
    record.disabled = !$("#note").value.trim() || (!weak && !$("#locator").value.trim()) ||
      (supported && checks.some(c => !c.checked));
  }
  finding.value = $("#locator").value = $("#note").value = "";
  checks.forEach(c => c.checked = false);
  $("#checks").oninput = update;
  update();
  record.onclick = async () => {
    const kind = finding.value;
    const assessment = kind === "insufficient_evidence" ? { kind, reason: $("#note").value } :
      { kind, source: $("#locator").value, observation: $("#note").value };
    if (kind === "supported") for (const c of checks) assessment[c.id] = c.checked;
    record.disabled = $("#back").disabled = true;
    try {
      await request("PUT", { topic: search.topic, revision: search.revision, reference, assessment }, "/agent/check");
      await reopen(reference);
    } catch {
      warn("Finding not confirmed. Check for short, visible text and reload to see if the search changed.");
    } finally {
      $("#back").disabled = false;
    }
  };
}

if (!personal) {
  settings("/api/discover/agent", "discover");
  schedules();
} else {
  $("#topic-schedule").removeAttribute("aria-haspopup");
  $("#topic-schedule").onclick = () => location.assign(`/schedule#${encodeURIComponent(`discover:${search.topic}`)}`);
}
await run(() => load());
if (!personal) try {
  const prior = await share("GET");
  if (prior && !$("dialog:modal")) $("#settings").click();
} catch {
  status.textContent = "Could not check sharing. Open Sharing access or stop this launch with Ctrl+C.";
}
