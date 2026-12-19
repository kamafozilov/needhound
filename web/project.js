import { publicNavigation, settings, timeLeft } from "/access.js";

const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const session = $('meta[name="needhound-session"]').content;
const folder = location.pathname === "/folder";
const personal = publicNavigation(folder ? "folder" : "github");
const repositories = "public/github";
let scope;
const descriptions = {
  "README.md": "Word count and common technical terms",
  "Cargo.toml": "Rust package or workspace and dependency count",
  "package.json": "Dependencies and scripts, including test setup",
  "pyproject.toml": "Python tool sections and dependency count",
};

function sidebar(expanded) {
  $("nav").classList.toggle("rail", !expanded);
  $("#toggle").setAttribute("aria-expanded", expanded);
}
sidebar(!compact.matches);
compact.onchange = () => sidebar(!compact.matches);
$("#toggle").onclick = () => sidebar($("nav").classList.contains("rail"));

async function request(method, body, path = "project") {
  const response = await fetch(`/api/${path}`, {
    method, body, mode: "same-origin",
    headers: { "X-NeedHound-Session": session, "Content-Type": "application/json" },
  });
  if (!response.ok) throw new Error(String(response.status));
  if (method !== "DELETE") return response.json();
}

function finish(message) {
  $("#workspace").hidden = true;
  $("aside").hidden = true;
  $("#status").textContent = message;
  $("#status").hidden = false;
  if (personal) {
    const button = document.createElement("button");
    button.textContent = folder ? "Back to folder selection" : "Back to GitHub";
    button.onclick = () => location.replace(folder ? "/folder" : "/github");
    $("#status").append(document.createElement("br"), button);
  }
}

async function openResults(id, reference) {
  const path = `${repositories}/${id}/results${reference ? `/${reference}` : ""}`;
  $("main").inert = true;
  try {
    const records = await request("GET", undefined, path);
    $("#choose-repository").hidden = $("#summary").hidden = $("#revision").hidden = $("#preview").hidden = true;
    publicSource(records[0].github.repository);
    await archive(records);
  } catch {
    $("#choose-repository").hidden = true;
    finish("Could not open these saved results. No public request was made.");
  } finally {
    $("main").inert = false;
  }
}

function chooseFolder() {
  const panel = $("#choose-folder"), button = $("#pick-folder"), status = $("#status");
  $("#choose-repository").remove();
  panel.hidden = false;
  button.onclick = async () => {
    status.hidden = true;
    button.disabled = true;
    button.textContent = "Waiting for folder...";
    try {
      const review = await request("PUT", "{}", "folder");
      if (!review) {
        status.textContent = "Canceled. No files read or link saved.";
        status.hidden = false;
        return;
      }
      scope = { nonce: review.nonce };
      panel.hidden = true;
      $("#privacy").textContent = "Only a successful read saves the path, folder identity, file names and fingerprints on this computer. NeedHound doesn’t send files or run code.";
      showReview(review);
    } catch (error) {
      status.textContent = {
        408: "The folder dialog timed out. Choose a folder again.",
        422: "Choose a standalone project outside the library, without links, inherited ignore rules or unsafe ignore files.",
        423: "A folder dialog or read is already open. Finish it first.",
        503: "Could not open the system folder dialog. On Linux, use Zenity or run needhound serve --project with the absolute folder path.",
      }[error.message] ?? "Could not confirm the selection. Reload and try again.";
      status.hidden = false;
    } finally {
      button.disabled = false;
      button.textContent = "Choose folder";
    }
  };
}

async function chooseProject() {
  $("nav [aria-current]").remove();
  $("h1").textContent = folder ? "Local folder" : "GitHub";
  $("main .accent").textContent = "Offline";
  $("#status").hidden = true;
  $("#sharing").remove();
  $("#schedule-panel").remove();
  if (folder) return chooseFolder();
  const form = $("#choose-repository");
  const name = $("#name");
  name.value = "";
  form.onsubmit = async event => {
    event.preventDefault();
    form.inert = true;
    try {
      scope = await request("PUT", JSON.stringify({ repository: name.value }), repositories);
      form.hidden = true;
      showRepository(scope.repository);
    } catch (error) {
      $("#status").hidden = false;
      $("#status").textContent = error.message === "422" ?
        "Use owner/repository or https://github.com/owner/repository without extra paths, credentials or query parameters." :
        "Could not start this review. Check for a read in another tab and try again.";
      form.inert = false;
      name.focus();
    }
  };
  form.hidden = false;
  try {
    const history = await request("GET", undefined, repositories);
    $("#repositories").hidden = !history.length;
    for (const entry of history) {
      const row = document.createElement("div");
      const label = document.createElement("b");
      label.textContent = entry.repository;
      const info = document.createElement("small");
      info.textContent = `ID ${entry.repository_id} · ${entry.commit.slice(0, 10)} · ${entry.files.join(", ")}`;
      label.append(info);
      row.append(label);
      if (entry.count) {
        const saved = document.createElement("button");
        saved.type = "button";
        saved.textContent = `Saved results (${entry.count})`;
        saved.onclick = () => openResults(entry.project_id);
        row.append(saved);
      }
      const review = document.createElement("button");
      review.type = "button";
      review.textContent = entry.pending ? "Summary pending" : "Review again";
      review.disabled = entry.pending;
      review.onclick = () => {
        name.value = entry.repository;
        form.requestSubmit();
      };
      row.append(review);
      $("#repositories div").append(row);
    }
  } catch {
    if (!form.hidden) {
      $("#status").hidden = false;
      $("#status").textContent = "Could not read linked repositories. Reload to try again.";
    }
  }
}

function selected() {
  return Array.from(document.querySelectorAll("#choices input:checked"), input => input.value);
}

function update() {
  const files = selected();
  $("#selected").textContent = `${files.length} ${files.length === 1 ? "file" : "files"} selected`;
  $("#selection").textContent = files.join(", ") || "Select a file to continue.";
  $("#approve").disabled = !files.length;
}

function publicSource(name) {
  $("main .accent").textContent = personal ? "Public repository" : "GitHub repository";
  $("#folder-icon").setAttribute("hidden", "");
  $("#link-icon").removeAttribute("hidden");
  $("#root").textContent = name;
  $("#status").hidden = true;
  $("#workspace").hidden = $("aside").hidden = false;
}

function showRepository(name) {
  publicSource(name);
  $("#repository").hidden = $("#approve").disabled = false;
  $("#review").hidden = true;
  $("#step").textContent = "Review connection";
  $("#selected").textContent = "api.github.com";
  $("#selection").textContent = `Look up ${name} without signing in. GitHub receives this repository name, metadata requests and your IP address.`;
  $("#scope-help").textContent = "No local files, account credentials or previous project data are sent.";
  $("#boundary").textContent = "Read only";
  $("#privacy").textContent = "No clone, link or AI request. GitHub limits anonymous requests. Cancel now to stay offline.";
  $("#approve").textContent = "Check repository";
  $("#approve").onclick = async () => {
    $("#approve").disabled = $("#cancel").disabled = true;
    $("#approve").textContent = "Checking GitHub...";
    try {
      const review = personal ? await request("POST", JSON.stringify(scope), repositories) : await request("PUT");
      if (personal) scope = { repository: review.github.repository, nonce: review.nonce };
      showReview(review);
    } catch (error) {
      remoteFailure(error, true);
    }
  };
}

function remoteFailure(error, checking = false) {
  if (personal && error.message === "409") return finish("The review expired, changed in another tab or no longer matches GitHub. Start a new review.");
  if (personal && error.message === "423") return finish("Another read is running or a summary is pending. Check Home → Activity.");
  const reason = {
    404: checking ? "Repository or revision not found, empty or private." : "This public revision is no longer available.",
    429: "GitHub denied or rate-limited this request. Try again later.",
    409: checking ? "Unsupported branch or incomplete repository metadata." : "A selected file was empty, invalid or did not match the review.",
    502: "Could not complete the GitHub read. Check your connection and the repository size.",
  }[error.message] ?? "Could not confirm this review.";
  finish(personal ? `${reason} Check Activity or open saved results offline.` :
    `${reason} No new analysis. Restart to review again, or open saved results offline with needhound serve --results PROJECT_ID.`);
}

function showReview({ root, sources, rules = [], github, branch }) {
  if (github) {
    publicSource(github.repository);
    $("#repository").hidden = true;
    $("#review").hidden = $("#revision").hidden = $("#cancel").disabled = false;
    $("#revision").textContent = `${personal ? `ID ${github.repository_id}` : "Public"} · ${branch} · ${github.commit}`;
    $("#file-help").textContent = "Choose root files at this commit. No local changes are included.";
    $("#step").textContent = "Review access";
    $("#scope-help").textContent = "Fetch only the selected files from api.github.com by object ID. No sign-in or clone.";
    $("#boundary").textContent = "Read from GitHub";
    $("#privacy").textContent = "Save the repository link, commit and file names locally after a successful read. No raw files saved. No agent or cost.";
    $("#approve").textContent = "Link and read";
    $("#approve").onclick = () => decide(true, github.commit);
  } else {
    $("#root").textContent = root;
  }
  for (const { name, unavailable, size } of sources) {
    const row = $("#choice").content.firstElementChild.cloneNode(true);
    row.querySelector("b").textContent = name;
    row.querySelector("small").textContent = unavailable ?
      "Unavailable, unsafe or over 64 KiB" : descriptions[name] + (size ? ` · ${size.toLocaleString()} bytes` : "");
    const box = row.querySelector("input");
    box.value = name;
    box.disabled = unavailable;
    box.checked = !personal && !unavailable && name === "README.md";
    box.onchange = update;
    $("#choices").append(row);
  }
  $("#missing").hidden = sources.some(s => !s.unavailable);
  if (rules.length) {
    $("#rules").hidden = false;
    $("#rule-names").textContent = rules.map(r => r.name).join(", ");
    $("#policy").textContent = `Also read: ${rules.map(r => r.name).join(", ")}`;
  }
  update();
  $("#status").hidden = true;
  $("#workspace").hidden = false;
  $("aside").hidden = false;
}

function showPreview({ project_id, snapshot, recorded }) {
  $("#review").hidden = true;
  $("#summary").hidden = false;
  $("#outcome").textContent = project_id ?
    "Linked on this computer. The draft uses only these observations." :
    "No usable files. Nothing linked. Check the skipped files and start a new review.";
  for (const [id, lines] of [["#facts", snapshot.facts], ["#skipped", snapshot.skipped]]) {
    $(id).hidden = !lines.length;
    for (const line of lines) {
      if (id === "#facts") {
        const title = document.createElement("h4");
        title.textContent = line.split(":")[0];
        $(id).append(title);
      }
      const p = document.createElement("p");
      p.textContent = id === "#facts" ? line.slice(line.indexOf(":") + 2) : line;
      $(id).append(p);
    }
  }
  $("aside").hidden = !project_id;
  if (!project_id) return;
  if (personal) {
    $("#outcome").textContent = "Linked on this computer. These observations are not a recommendation.";
    $("#scope").hidden = $("footer").hidden = true;
    $("#preview").hidden = false;
    $("#step").textContent = "Reviewed files";
    $("#preview label").textContent = snapshot.used.join(", ");
    $("#edit-help").textContent = "Local draft · Not sent or saved";
    $("#reset").hidden = $("#sources").hidden = true;
    $("#draft").readOnly = true;
    $("#draft").value = snapshot.draft;
    $("#boundary").textContent = "Local only";
    $("#privacy").textContent = folder ?
      "The folder path, identity, file names and fingerprints stay on this computer. No raw files or draft saved. Choose the folder again for another read." :
      "Only the link, commit, file names and fingerprints are kept. No agent received this draft. Review again to rebuild it.";
    if (!folder) {
      $("#project-schedule").hidden = false;
      $("#project-schedule").textContent = "Set up Review first";
      $("#project-schedule").removeAttribute("aria-haspopup");
      $("#project-schedule").onclick = () => location.assign(`/schedule#${encodeURIComponent(`project:${project_id}`)}`);
    }
    if (recorded) {
      $("#unchanged").hidden = false;
      const button = document.createElement("button");
      button.id = "open-record";
      button.textContent = "Open original result";
      button.onclick = () => openResults(project_id, recorded);
      $("#previous").replaceWith(button);
    }
    return;
  }
  if (recorded) {
    $("#unchanged").hidden = false;
    $("#previous").textContent = `needhound serve --results ${project_id}:${recorded}`;
  }
  $("#sharing").hidden = false;
  $("#scope").hidden = true;
  $("#approve").hidden = $("#cancel").hidden = true;
  $("#preview").hidden = false;
  $("#sources").textContent = `Based on ${snapshot.used.join(", ")}.`;
  $("#draft").value = snapshot.draft;
  $("#reset").onclick = () => { $("#draft").value = snapshot.draft; };
  $("#project-id").textContent = `Project ID: ${project_id}`;
  for (const button of document.querySelectorAll("#destinations button")) {
    button.onclick = () => {
      const draft = $("#draft").value;
      const lines = draft.split("\n");
      const ids = snapshot.facts.filter(fact => lines.includes(fact)).map(fact => fact.split(":")[0]);
      review({ project_id, draft }, button.id, ids);
    };
  }
  edit();
}

const date = seconds => new Date(seconds * 1000).toLocaleString();

function schedules(projectId) {
  const button = $("#project-schedule");
  button.hidden = $("#schedules").hidden = false;
  const api = (method, body, path = "/review") =>
    request(method, JSON.stringify(body), `project/schedule${path}`);
  button.onclick = $("#schedules").onclick = async () => {
    document.body.append($("#schedule-panel").content.cloneNode(true));
    const dialog = $("#schedule"), next = $("#schedule-next"), back = $("#schedule-back");
    const stop = $("#stop-schedule"), exit = $("#exit-schedule");
    let offer;
    async function run(action) {
      for (const control of dialog.querySelectorAll("button, select")) control.disabled = true;
      try {
        await action();
      } catch {
        $("#schedule-error").textContent = "Could not confirm the change. Check Library → Activity. Start a new project review if the scope or schedule changed.";
        next.hidden = back.hidden = stop.hidden = true;
      } finally {
        for (const control of dialog.querySelectorAll("button, select")) control.disabled = false;
      }
    }
    function showScope({ source, files }) {
      $("#schedule-name").textContent = source.repository ?? source.root;
      $("#schedule-files").textContent = files.join(" · ");
      $("#schedule-source").textContent = source.repository ?
        `Public GitHub · Repository ID ${source.repository_id}` : "Local folder · Include current edits";
      $("#schedule-policy").textContent = source.repository ?
        `Follow new commits on ${source.branch} only while it is the default branch. Pin each read to one commit. api.github.com sees your IP, repository, branch, tree and blob requests. No sign-in or local data.` :
        `Folder ID ${source.identity}. Project ignore rules: ${source.rules.map(r => r.name).join(", ") || "none"}. Changes to these rules pause reads. Personal Git rules do not apply.`;
    }
    async function manage() {
      const { schedule: s, scope } = await api("GET", undefined, "");
      const mode = s.hours ? `Review first · Every ${s.hours}h` : "Manual";
      button.textContent = s.pending ? "Ready to review" : s.hours ? `Review first · ${s.hours}h` : "Schedule · Manual";
      $("#schedule-title").textContent = "Project schedule";
      $("#schedule-state").textContent = s.scope_changed ? "Paused · Scope changed" :
        s.pending ? `${mode} · Open needhound serve --draft ${projectId}` :
        s.hours ? `${mode} · ${s.due * 1000 < Date.now() ? "Last due" : "Next slot"}: ${date(s.due)}` : "Manual · No recurring reads";
      $("#schedule-last").textContent = s.status ? `Last update: ${s.status} · ${date(s.updated)}` : "";
      showScope(scope);
      $("#schedule-manage").hidden = next.hidden = s.pending;
      $("#hours").value = s.hours || 24;
      next.textContent = "Review schedule";
      stop.hidden = !s.hours;
      back.hidden = true;
      stop.onclick = () => run(async () => {
        await api("DELETE", undefined, `/${s.version}`);
        await manage();
      });
      next.onclick = () => run(async () => {
        offer = await api("PUT", { hours: Number($("#hours").value), version: s.version, files: scope.files });
        const { first, hours, project } = offer.consent;
        showScope(project.scope);
        $("#schedule-title").textContent = "Review first";
        $("#schedule-state").textContent = `Every ${hours}h · First slot ${date(first)}`;
        $("#schedule-last").textContent = s.hours ? "This replaces the current schedule." : "";
        $("#schedule-manage").hidden = stop.hidden = true;
        back.hidden = false;
        next.textContent = project.scope.source.repository ? "Allow recurring GitHub reads" : "Allow recurring folder reads";
        dialog.querySelector("article").scrollTop = 0;
        next.onclick = () => run(async () => {
          await api("POST", offer);
          offer = null;
          await manage();
        });
      });
    }
    back.onclick = () => run(async () => {
      await api("DELETE", offer);
      offer = null;
      await manage();
    });
    dialog.oncancel = event => { event.preventDefault(); exit.click(); };
    dialog.onclose = () => dialog.remove();
    exit.onclick = () => run(async () => {
      if (offer) {
        const pending = offer;
        offer = null;
        await api("DELETE", pending);
      }
      dialog.close();
    });
    dialog.showModal();
    await run(manage);
  };
}

function scheduled({ scheduled: preview, scope, version, updated, github }) {
  $("#status").hidden = true;
  $("#workspace").hidden = false;
  if (github) {
    publicSource(github.repository);
    $("#revision").hidden = false;
    $("#revision").textContent = `Public · ID ${github.repository_id} · ${scope.source.branch} · ${github.commit}`;
  } else {
    $("#root").textContent = scope.source.root;
  }
  showPreview(preview);
  $("#step").textContent = "Scheduled summary";
  $("#outcome").textContent = `Changed observations · ${date(updated)}. No new read or analysis.`;
  $("#privacy").textContent = "Use this summary to edit and review sharing in this window, or discard it. Both clear the pending summary. Neither sends anything.";
  $("#sharing").hidden = $("#reset").hidden = $("#edit-help").hidden = $("#draft").readOnly = true;
  const discard = $("#discard"), use = $("#use-summary");
  $("aside footer").hidden = discard.hidden = use.hidden = false;
  for (const button of [discard, use]) button.onclick = async () => {
    discard.disabled = use.disabled = true;
    try {
      await request("POST", JSON.stringify({ version, keep: button === use }));
      if (button === discard) return finish("Summary discarded. Nothing shared.");
      discard.hidden = use.hidden = true;
      $("#sharing").hidden = false;
      edit();
    } catch {
      finish("Could not confirm this summary. Check Library → Activity and reopen the pending review.");
    }
  };
}

function edit() {
  $("#step").textContent = "Outgoing preview";
  $("#boundary").textContent = "Local only";
  $("#privacy").textContent = "No recipient, no charge. Edits stay on this page until you choose a review.";
  $("#draft").readOnly = false;
  $("#summary").hidden = $("#edit-help").hidden = $("#reset").hidden = false;
  $("#pair").hidden = $("footer").hidden = $("#project-id").hidden = true;
  $("#cli").disabled = $("#codex").disabled = $("#report").disabled = false;
  $("#result").hidden = true;
}

function showResult({ recorded_at, idea_id, project_id, agent_claims, reviewed_observations, github }) {
  const recommendation = !!reviewed_observations;
  $("#result").hidden = false;
  $("#recorded").textContent = `Recorded locally · ${recorded_at} UTC`;
  $("#provenance").hidden = !github;
  if (github) $("#provenance").textContent = `GitHub · ${github.repository} (ID ${github.repository_id}) · ${github.commit}`;
  if ($("#workspace").contains($("#result"))) {
    $("#offline").hidden = false;
    $("#reopen").textContent = `needhound serve --results ${project_id}`;
  }
  $("#title").textContent = agent_claims.title ?? "Insufficient evidence";
  $("#comparison").hidden = $("#observations").hidden = $("#idea-id").hidden = !recommendation;
  $("#claims").textContent = recommendation ? "Agent assessment · Not verified" : "What's missing · Agent assessment";
  $("#trigger").textContent = agent_claims.trigger ?? agent_claims.reason;
  $("#suggestion").hidden = !recommendation;
  if (!recommendation) return;
  $("#idea-id").textContent = idea_id ? `Idea ID: ${idea_id}` :
    "Check for a match in Home → Review updates.";
  $("#citations").replaceChildren(...reviewed_observations.map(({ id, text }) => {
    const p = document.createElement("p");
    p.textContent = `${id}: ${text}`;
    return p;
  }));
  $("#suggestion").textContent = agent_claims.proposal;
  $("#existing").textContent = `${agent_claims.alternative}: ${agent_claims.existing_capability}`;
  $("#remaining").textContent = agent_claims.gap;
}

async function archive(results) {
  $("#review").hidden = $("#scope").hidden = $("#status").hidden = $("#offline").hidden = true;
  $("#cancel").hidden = $("#approve").hidden = true;
  $("#workspace").hidden = $("aside").hidden = false;
  $("main .accent").textContent = "Offline";
  $("#root").textContent = `Project ID: ${results[0].project_id}`;
  $("article").prepend($("#result"));
  function browse() {
    $("#pair").hidden = $(".privacy").hidden = $("footer").hidden = true;
    $("#archive").hidden = false;
    $("#step").textContent = "Recorded result";
    $("#export").disabled = false;
  }
  for (const result of results) {
    const row = document.createElement("button");
    const title = document.createElement("strong");
    title.textContent = result.agent_claims.title ?? "Insufficient evidence";
    const meta = document.createElement("span");
    meta.textContent = `${result.recorded_at} UTC · ${result.idea_id ? "Recommendation" : result.reviewed_observations ? "Needs review" : "No idea"}`;
    row.append(title, meta);
    row.onclick = () => {
      for (const item of $("#history").children) item.setAttribute("aria-pressed", item === row);
      showResult(result);
      const decision = $("#decision");
      decision.hidden = personal || !result.idea_id;
      decision.textContent = "Check current decision";
      decision.onclick = async () => {
        try {
          const state = await request("GET", undefined, `project/${result.idea_id}/decision`);
          if (row.getAttribute("aria-pressed") === "true") decision.textContent = `Current decision: ${state} · Refresh`;
        } catch {
          decision.textContent = "Could not check decision. Retry";
        }
      };
      $("article").scrollTop = 0;
      if (!personal) $("#export").onclick = () => exportResult(result, browse);
    };
    $("#history").append(row);
  }
  browse();
  $("#history").firstElementChild.click();
  if (personal) {
    $("#export").remove();
    return;
  }
  $("#export").disabled = true;
  try {
    const prior = await share("GET");
    $("#export").textContent = prior.ended ? "Clear previous review" : "Revoke previous access";
    afterEnd = channel => {
      if (channel === prior.channel) location.reload();
    };
    $("#export").onclick = () => stop(prior.channel, () => location.reload());
    for (const row of $("#history").children) row.disabled = true;
  } catch (error) {
    if (error.message !== "410") {
      finish("Could not check CLI access. Stop NeedHound in the terminal with Ctrl+C.");
      return;
    }
  }
  $("#export").disabled = false;
}

async function exportResult(result, browse) {
  $("#archive").hidden = true;
  try {
    const offer = await share("POST", { recipient: "result", context: result });
    $("#pair").hidden = $(".privacy").hidden = $("footer").hidden = false;
    $("#processes").hidden = $("#read").hidden = true;
    $("#recipient").textContent = "NeedHound CLI";
    $("#instructions").textContent = "Run this command in a private terminal. It prints the displayed result once as JSON after approval.";
    $("#command").textContent = `needhound result ${offer.channel}`;
    $("#verify").textContent = "Match the PID below with the one in your terminal before releasing.";
    $("#step").textContent = "Review result";
    $("#boundary").textContent = "Terminal output";
    $("#privacy").textContent = "Includes this project ID, time, idea ID if present and recorded result. No decision, draft or other records.";
    $("#back").hidden = $("#back").disabled = false;
    $("#release").textContent = "Release to CLI";
    watch(offer, result, browse);
  } catch {
    finish("Could not prepare the CLI review. Restart the results command.");
  }
}

function share(method, data) {
  return request(method, JSON.stringify(data), "share");
}

async function stop(channel, reset) {
  $("#back").disabled = $("#release").disabled = $("#allow-return").disabled = true;
  try {
    await share("DELETE", { channel });
    reset();
  } catch {
    finish("Could not confirm revocation. Stop NeedHound in the terminal with Ctrl+C.");
  }
}

async function review(context, recipient, evidence_ids) {
  const codex = recipient !== "cli";
  const report = recipient === "report";
  $("#report").disabled = true;
  $("#draft").readOnly = $("#cli").disabled = $("#codex").disabled = $("#reset").disabled = true;
  $("#invalid").hidden = true;
  let offer;
  try {
    offer = await share("POST", { recipient, context });
  } catch (error) {
    edit();
    $("#invalid").hidden = false;
    $("#invalid").textContent = error.message === "422" || error.message === "413" ?
      "Use nonempty plain text up to 4 KiB. Remove slashes and control characters." :
      "Could not prepare a review. Reload to check for an existing connection.";
    return;
  } finally {
    $("#reset").disabled = false;
  }
  $("#draft").value = context.draft;
  $("#step").textContent = "Review release";
  $("#summary").hidden = $("#edit-help").hidden = $("#reset").hidden = true;
  $("#pair").hidden = $("footer").hidden = $("#project-id").hidden = false;
  $("#setup").hidden = $("#check").hidden = $("#read").hidden = false;
  $("#return").hidden = true;
  $("#recipient").textContent = codex ? "Codex · Local MCP" : "NeedHound CLI";
  $("#instructions").textContent = codex ?
    "With needhound on your PATH, start a trusted Codex session in a separate, empty folder." :
    "Run this in a private terminal with needhound on your PATH. Keep the command open.";
  $("#command").textContent = codex ?
    `codex -c 'mcp_servers.needhound={command="needhound",args=["mcp",${report ? '"--report",' : ""}"${offer.channel}"]}'` :
    `needhound context ${offer.channel}`;
  $("#verify").textContent = codex ?
    "Check that the bridge PID below belongs to the needhound process started by your Codex process (PPID). We check your local user and bridge PID, not the app or account." :
    "Match the PID below with the one printed in your terminal. We check your local user and process ID, not the app.";
  $("#processes").hidden = !codex;
  $("#permission").textContent = codex ?
    "Only this connection can call read_context for 5 minutes. It gets the project ID and exact text on the right." :
    "Print the project ID and exact text on the right once as JSON, immediately after release.";
  if (report) $("#permission").textContent += " The return tool stays locked until a separate approval.";
  $("#boundary").textContent = codex ? "Provider usage" : "Terminal output";
  $("#privacy").textContent = codex ?
    "Codex may send this to its provider. Plan limits and charges are unknown. NeedHound makes no model call." :
    "No model call or provider charge. Anyone who can see or record the output can read this draft.";
  $("#draft").scrollTop = 0;
  $("article").scrollTop = $("main").scrollTop = 0;
  $("#back").disabled = $("#back").hidden = false;
  $("#back").textContent = "Back to edit";
  $("#release").hidden = false;
  $("#release").disabled = true;
  $("#release").textContent = codex ? "Release to Codex" : "Release to CLI";
  watch(offer, context, edit, evidence_ids);
}

function watch(offer, context, reset, evidence_ids) {
  let timer;
  let generation = 0;
  $("#back").onclick = () => {
    generation++;
    clearTimeout(timer);
    stop(offer.channel, reset);
  };
  afterEnd = channel => {
    if (channel !== offer.channel) return;
    generation++;
    clearTimeout(timer);
    reset();
  };
  function update(state) {
    const { channel, pid, released, ended, returning, result, conflict } = state;
    const report = offer.recipient === "report";
    const exporting = offer.recipient === "result";
    const approval = { channel, pid, recipient: offer.recipient, context };
    $("#release").disabled = !pid || released || ended;
    $("#release").hidden = released || ended;
    $("#back").textContent = released && !ended ? "Revoke access" : exporting ? "Back to results" : "Back to edit";
    $("#connection").textContent = ended ? "Connection ended. No further access." :
      released ? `Released to PID ${pid} · ${timeLeft(state)}` : pid ? `Connected · PID ${pid}` : "Waiting for a connection...";
    if (report && released) {
      $("#setup").hidden = $("#check").hidden = $("#read").hidden = true;
      $("#return").hidden = ended || !!result;
      $("#allow-return").hidden = returning;
      $("#return-title").textContent = returning ? "Waiting for one result" : "Allow one result?";
      $("#eligible").textContent = evidence_ids.length ?
        `Evidence IDs: ${evidence_ids.join(", ")}. Only unchanged lines in this draft can be cited.` :
        "No unchanged observations. Only an insufficient evidence reason can be saved.";
      $("#retention").textContent = returning ?
        "Ask the agent to call read_context for the review ID and evidence IDs, then submit_result. No status changes or actions are allowed." :
        "Save one recommendation with cited observations or a reason for insufficient evidence. The agent may echo your draft. Results stay in your local library after revocation.";
      if (conflict && !result) {
        $("#return").hidden = false;
        $("#return-title").textContent = "Different result rejected";
        $("#retention").textContent = `This draft already has a result. To see it, run needhound serve --results ${context.project_id}`;
      }
      if (result && $("#result").hidden) showResult(result);
    }
    if (ended) return;
    async function approve(allow) {
      const current = ++generation;
      clearTimeout(timer);
      $("#release").disabled = $("#back").disabled = $("#allow-return").disabled = true;
      try {
        if (!exporting && $("#draft").value !== context.draft) throw new Error();
        const next = allow ? await request("PUT", JSON.stringify({ approval, evidence_ids }), "return") :
          await share("PUT", approval);
        if (current === generation) update(next);
      } catch {
        if (current === generation) uncertain();
      } finally {
        if (current === generation) $("#back").disabled = $("#allow-return").disabled = false;
      }
    }
    $("#release").onclick = () => approve(false);
    $("#allow-return").onclick = () => approve(true);
    timer = setTimeout(async () => {
      const current = generation;
      try {
        const next = await share("GET");
        if (next.channel !== channel) throw new Error();
        if (current === generation) update(next);
      } catch (error) {
        if (current !== generation) return;
        if (error.message === "410") reset();
        else uncertain();
      }
    }, 1000);
  }
  function uncertain() {
    $("#connection").textContent = "Access unknown. Revoke or stop the service with Ctrl+C.";
    $("#release").hidden = $("#allow-return").hidden = true;
    $("#back").textContent = "Revoke access";
  }
  update(offer);
}

async function decide(approve, commit) {
  const files = selected();
  for (const el of document.querySelectorAll("input, footer button")) el.disabled = true;
  try {
    if (approve) {
      if (commit) $("#approve").textContent = "Reading GitHub...";
      const preview = personal ?
        await request("POST", JSON.stringify({ ...scope, files, commit }), folder ? "folder" : `${repositories}/files`) :
        await request("POST", JSON.stringify({ files, commit }));
      showPreview(preview);
      if (!personal && preview.project_id) schedules(preview.project_id);
    }
    else {
      if (personal) {
        await request("DELETE", JSON.stringify(scope), folder ? "folder" : repositories);
        location.replace(folder ? "/folder" : "/github");
        return;
      }
      await request("DELETE");
      finish("Canceled. No file contents read or link saved. Restart the command to review again.");
    }
  } catch (error) {
    if (folder) return finish(error.message === "423" ?
      "Another read is running or a summary is pending. Check Home → Activity." :
      "The review expired, changed in another tab or could not be confirmed. Check the folder and choose it again.");
    if (personal) return remoteFailure(error);
    if (error.message === "423") return finish("Project busy or awaiting review. Check Library → Activity before starting another read.");
    if (commit) return remoteFailure(error);
    finish(error.message === "409" ?
      "The folder changed or could not be read safely. No link saved. Restart the command to review the files again." :
      "This review ended or could not be confirmed. Restart the command to review again.");
  }
}

$("#approve").onclick = () => decide(true);
$("#cancel").onclick = () => decide(false);
let afterEnd;
if (personal) await chooseProject();
else try {
  settings("/api", "folder", { ended: channel => afterEnd?.(channel) });
  const data = await request("GET");
  if (data.results) await archive(data.results);
  else if (data.scheduled) scheduled(data);
  else if (data.repository) showRepository(data.repository);
  else showReview(data);
} catch {
  finish("This read has ended. Restart the command for another read.");
  $("main .accent").textContent = "Review closed";
  try {
    const status = await share("GET");
    if (status.result) {
      $("#workspace").hidden = false;
      $("#review").hidden = $("#workspace .origin").hidden = true;
      showResult(status.result);
    }
    if (!$("#access")) $("#settings").click();
  } catch (error) {
    if (error.message !== "410") finish("Review unavailable. Stop NeedHound with Ctrl+C to end any access.");
  }
}
